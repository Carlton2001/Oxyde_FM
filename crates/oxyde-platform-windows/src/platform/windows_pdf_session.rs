//! One self-worker per Viewer PDF keeps the document open, as browsers do, so a
//! page far into a long document renders without reloading it. Requests are a
//! page index (u32 LE), flagged with `TEXT_REQUEST` for the page's text; replies
//! are length-prefixed preview-protocol frames, or the text codec's for text.
use super::pdf_text::{self, TEXT_REQUEST};
use super::windows_pdfium::Document;
use super::windows_preview_worker::Worker;
use crate::models::CommandError;
use crate::utils::preview_protocol::{self, Reply};
use std::{
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

/// Native PDF rendering stays within the still-preview job size.
const MEMORY_BYTES: usize = 1024 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(15);
const CLOSE_DEADLINE: Duration = Duration::from_secs(2);
const CLOSE_DOCUMENT: u32 = u32::MAX;
const DOCUMENT_CLOSED: &str = "pdf-document-closed";
/// Workers a session starts again after failed requests: a document that ends each
/// one stays closed.
const MAX_RESTARTS: u32 = 3;
/// Viewer pages stay within the preview reply's side bound.
const VIEWER_SIDE: u32 = preview_protocol::PREVIEW.side;
mod previews;

pub(super) fn run_previews() -> io::Result<()> {
    previews::run("pdf-thumbnail", "pdf")
}

/// The same requests for the thumbnails of videos, all of one size.
pub(super) fn run_video_thumbnails() -> io::Result<()> {
    // Kept for the whole session: the handlers stay loaded between two files.
    let _com = super::windows_com::ComApartment::sta_or_existing().map_err(io::Error::other)?;
    previews::run("video-shell", "video-shell")
}

fn frame(reply: Reply, output: &mut impl Write) -> io::Result<()> {
    let mut bytes = Vec::new();
    preview_protocol::encode(reply, &mut bytes)?;
    raw_frame(&bytes, output)
}

fn raw_frame(bytes: &[u8], output: &mut impl Write) -> io::Result<()> {
    output.write_all(&(bytes.len() as u32).to_le_bytes())?;
    output.write_all(bytes)?;
    output.flush()
}

fn error_reply(error: CommandError) -> Reply {
    Reply::Error {
        limit: false,
        detail: error.to_string(),
    }
}

/// Worker side: page sizes first, then one frame per request, the page's pixels or,
/// with `TEXT_REQUEST`, its text.
pub(super) fn run(path: &Path) -> io::Result<()> {
    let mut output = io::stdout().lock();
    let document = match Document::open(path) {
        Ok(document) => document,
        Err(error) => return frame(error_reply(error), &mut output),
    };
    let sizes = document.sizes();
    let opened = sizes.is_ok();
    frame(
        sizes.map(Reply::Text).unwrap_or_else(error_reply),
        &mut output,
    )?;
    if !opened {
        return Ok(());
    }
    let mut input = io::stdin().lock();
    let mut request = [0; 4];
    while input.read_exact(&mut request).is_ok() {
        let index = u32::from_le_bytes(request);
        if index == CLOSE_DOCUMENT {
            // The document and its file are released before the receipt. Killing
            // the worker is only a fallback, rather than the document-close protocol.
            drop(document);
            frame(Reply::Text(DOCUMENT_CLOSED.into()), &mut output)?;
            return Ok(());
        }
        if index & TEXT_REQUEST != 0 {
            let page = document.text(index & !TEXT_REQUEST);
            raw_frame(&pdf_text::encode(page), &mut output)?;
            continue;
        }
        let reply = document
            .render(index, VIEWER_SIDE)
            .map(|image| Reply::Images {
                frames: vec![image::Frame::new(image)],
                limited: false,
                natural_size: None,
            })
            .unwrap_or_else(error_reply);
        frame(reply, &mut output)?;
    }
    Ok(())
}

pub(super) struct Session {
    worker: Option<Worker>,
    output: std::fs::File,
    input: std::process::ChildStdin,
    sizes: Vec<(f32, f32)>,
    /// The executable and the document a new worker opens after a failed request;
    /// none once the session is closed.
    source: Option<(PathBuf, PathBuf)>,
    restarts: u32,
}

impl Session {
    pub(super) fn open(path: &Path) -> Result<Self, CommandError> {
        Self::open_in(&std::env::current_exe()?, path)
    }

    fn open_in(executable: &Path, path: &Path) -> Result<Self, CommandError> {
        let mut command = Command::new(executable);
        command
            .arg(oxyde_preview_protocol::modes::PREVIEW_FLAG)
            .arg("pdf-session")
            .arg(path);
        let (worker, output, input) =
            Worker::start_duplex_checked(command, MEMORY_BYTES, &|| Ok(()))?;
        let mut session = Self {
            worker: Some(worker),
            output,
            input,
            sizes: Vec::new(),
            source: Some((executable.to_path_buf(), path.to_path_buf())),
            restarts: 0,
        };
        let text = match session.reply(DEADLINE)? {
            Reply::Text(text) => text,
            Reply::Error { detail, .. } => return Err(CommandError::Other(detail)),
            _ => return Err(CommandError::Other("Unexpected PDF session reply".into())),
        };
        session.sizes = super::thumbnails::parse_pdf_sizes(&text)?;
        Ok(session)
    }

    fn reply(&mut self, deadline: Duration) -> Result<Reply, CommandError> {
        Ok(preview_protocol::decode(&self.frame(deadline)?)?)
    }

    /// Starts a new worker on the document when a failed request ended the last one,
    /// so that a page that stalls or crashes it leaves the other pages shown.
    fn revive(&mut self) -> Result<(), CommandError> {
        if self.worker.is_some() {
            return Ok(());
        }
        let source = self.source.clone().filter(|_| self.restarts < MAX_RESTARTS);
        let Some((executable, path)) = source else {
            return Err(CommandError::Other("PDF session is closed".into()));
        };
        self.restarts += 1;
        let mut fresh = Self::open_in(&executable, &path)?;
        if fresh.sizes.len() != self.sizes.len() {
            // The file changed: its pages are no longer the ones laid out.
            self.source = None;
            return Err(CommandError::Other(
                "The PDF changed since it was opened".into(),
            ));
        }
        // The spent session keeps the dead worker's pipes and closes nothing.
        self.worker = fresh.worker.take();
        std::mem::swap(&mut self.output, &mut fresh.output);
        std::mem::swap(&mut self.input, &mut fresh.input);
        Ok(())
    }

    /// Reads one frame, giving up when the worker stalls or exits.
    fn frame(&mut self, deadline: Duration) -> Result<Vec<u8>, CommandError> {
        let started = Instant::now();
        let mut header = [0; 4];
        self.read_exact(&mut header, started, deadline)?;
        let length = u32::from_le_bytes(header) as usize;
        if length == 0 || length > preview_protocol::MAX_REPLY {
            return Err(CommandError::Other("Invalid PDF session reply".into()));
        }
        let mut bytes = vec![0; length];
        self.read_exact(&mut bytes, started, deadline)?;
        Ok(bytes)
    }

    fn read_exact(
        &mut self,
        mut buffer: &mut [u8],
        started: Instant,
        deadline: Duration,
    ) -> io::Result<()> {
        while !buffer.is_empty() {
            let mut available = 0;
            unsafe {
                PeekNamedPipe(
                    HANDLE(self.output.as_raw_handle()),
                    None,
                    0,
                    None,
                    Some(&mut available),
                    None,
                )
            }
            .map_err(io::Error::other)?;
            if available == 0 {
                let worker = self
                    .worker
                    .as_mut()
                    .ok_or_else(|| io::Error::other("PDF session is closed"))?;
                if worker.child.try_wait()?.is_some() {
                    return Err(io::Error::other("PDF session worker exited"));
                }
                if started.elapsed() > deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "PDF session response exceeded its deadline",
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let count = (available as usize).min(buffer.len());
            let read = self.output.read(&mut buffer[..count])?;
            buffer = &mut buffer[read..];
        }
        Ok(())
    }
}

impl super::PdfSession<image::RgbaImage> for Session {
    fn close(&mut self) -> Result<(), CommandError> {
        // A closed session starts no new worker.
        self.source = None;
        if self.worker.is_none() {
            return Ok(());
        }
        let result = (|| {
            self.input.write_all(&CLOSE_DOCUMENT.to_le_bytes())?;
            self.input.flush()?;
            match self.reply(CLOSE_DEADLINE)? {
                Reply::Text(text) if text == DOCUMENT_CLOSED => Ok(()),
                _ => Err(CommandError::Other("Missing PDF close receipt".into())),
            }
        })();
        if result.is_ok() {
            if let Some(worker) = &self.worker {
                // Give the worker its normal exit after closing the document. A failed
                // handshake/exit still uses Worker's bounded kill-and-reap path.
                unsafe {
                    windows::Win32::System::Threading::WaitForSingleObject(
                        HANDLE(worker.child.as_raw_handle()),
                        1000,
                    );
                }
            }
        }
        drop(self.worker.take());
        result
    }

    fn sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }

    fn page(&mut self, index: u32) -> Result<image::RgbaImage, CommandError> {
        if index & TEXT_REQUEST != 0 {
            return Err(CommandError::Other("PDF page is out of range".into()));
        }
        self.revive()?;
        let sent = self
            .input
            .write_all(&index.to_le_bytes())
            .and_then(|()| self.input.flush());
        let reply = match sent {
            Ok(()) => self.reply(DEADLINE),
            Err(error) => Err(error.into()),
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                // A late answer would be read as the reply to the next page, so a
                // transport failure ends this worker; the next request starts another.
                drop(self.worker.take());
                return Err(error);
            }
        };
        match reply {
            Reply::Images { mut frames, .. } if frames.len() == 1 => {
                Ok(frames.remove(0).into_buffer())
            }
            Reply::Error { detail, .. } => Err(CommandError::Other(detail)),
            _ => Err(CommandError::Other("Unexpected PDF session reply".into())),
        }
    }

    fn has_text(&self) -> bool {
        true
    }

    fn text(&mut self, index: u32) -> Result<super::PdfPageText, CommandError> {
        if index & TEXT_REQUEST != 0 {
            return Err(CommandError::Other("PDF page is out of range".into()));
        }
        self.revive()?;
        let sent = self
            .input
            .write_all(&(index | TEXT_REQUEST).to_le_bytes())
            .and_then(|()| self.input.flush());
        let frame = match sent {
            Ok(()) => self.frame(DEADLINE),
            Err(error) => Err(error.into()),
        };
        if frame.is_err() {
            // As for pages: a late answer must not be read as the next reply.
            drop(self.worker.take());
        }
        pdf_text::decode(&frame?)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Also cover an opening result discarded before publication in the UI.
        let _ = super::PdfSession::close(self);
    }
}

#[cfg(feature = "test-support")]
pub fn open_fixture(executable: &Path, path: &Path) -> impl super::PdfSession<image::RgbaImage> {
    Session::open_in(executable, path).unwrap()
}
#[cfg(any(test, feature = "test-support"))]
pub fn write_pdf(path: &Path) {
    // Two red pages: 72x144 then 144x72 points.
    let pages = [(72, 144), (144, 72)];
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_string(),
    ];
    for (index, (width, height)) in pages.iter().enumerate() {
        let content = format!("1 0 0 rg 0 0 {width} {height} re f\n");
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << >> /Contents {} 0 R >>", 4 + index * 2));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    std::fs::write(path, pdf).unwrap();
}

#[cfg(test)]
mod tests {
    use super::super::PdfSession;
    use super::*;

    #[test]
    fn session_keeps_the_document_open_across_page_requests() {
        let executable = crate::platform::built_binary::path("oxyde");
        assert!(
            executable.is_file(),
            "Build oxyde.exe before native worker tests"
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("two.pdf");
        write_pdf(&path);

        let mut session = Session::open_in(&executable, &path).unwrap();
        assert_eq!(session.sizes().len(), 2);
        let last = session.page(1).unwrap();
        assert!(last.width() > last.height());
        let first = session.page(0).unwrap();
        assert!(first.height() > first.width());
        assert!(session.page(2).is_err());
        assert!(
            session.page(0).is_ok(),
            "A page error must not close the session"
        );
        drop(session);
        std::fs::remove_file(&path)
            .expect("Closing the native PDF session must release its source file");
    }

    #[test]
    fn session_answers_text_and_page_requests_in_turn() {
        let executable = crate::platform::built_binary::path("oxyde");
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("text.pdf");
        let content = "BT /F1 10 Tf 20 80 Td (Hello) Tj ET\n";
        crate::platform::windows_pdfium::write_pages(&path, &[(200, 100, 0, content)]);

        let mut session = Session::open_in(&executable, &path).unwrap();
        assert!(session.has_text());
        let page = session.text(0).unwrap();
        assert_eq!(page.text.trim_end(), "Hello");
        assert_eq!(page.boxes.len(), page.text.chars().count());
        assert!(session.page(0).is_ok());
        assert!(session.text(1).is_err());
        assert!(
            session.text(0).is_ok(),
            "A page error must not close the session"
        );
        assert!(session.text(TEXT_REQUEST).is_err());
        assert!(session.page(TEXT_REQUEST).is_err());
        session.close().unwrap();
    }

    #[test]
    fn a_failed_request_starts_a_new_worker_a_few_times_but_not_once_closed() {
        let executable = crate::platform::built_binary::path("oxyde");
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("two.pdf");
        write_pdf(&path);

        let mut session = Session::open_in(&executable, &path).unwrap();
        for _ in 0..MAX_RESTARTS {
            // As a request that timed out or crashed the worker leaves it.
            drop(session.worker.take());
            assert!(session.text(0).is_ok());
            assert!(session.page(1).is_ok());
        }
        drop(session.worker.take());
        assert!(session.page(0).is_err(), "Restarts are bounded");

        let mut session = Session::open_in(&executable, &path).unwrap();
        session.close().unwrap();
        assert!(session.page(0).is_err());
        assert!(session.text(0).is_err());
    }

    #[test]
    fn a_document_with_other_pages_is_not_reopened() {
        let executable = crate::platform::built_binary::path("oxyde");
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("changed.pdf");
        write_pdf(&path);

        let mut session = Session::open_in(&executable, &path).unwrap();
        drop(session.worker.take());
        crate::platform::windows_pdfium::write_pages(&path, &[(72, 72, 0, "")]);
        assert!(session.page(0).is_err());
        write_pdf(&path);
        assert!(session.page(0).is_err(), "A changed document stays closed");
    }
}
