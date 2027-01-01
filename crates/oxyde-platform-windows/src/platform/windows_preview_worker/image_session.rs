//! Bounded LPAC sessions amortize process startup across nearby image requests: one to
//! two seconds for the first, which copies the executable, about 15 ms for the next. Tooltips, the Viewer, audio covers and the fields read
//! for batch renaming use separate sessions: a Viewer image needs a larger job, and none
//! waits for another.
//! A compromised decoder can retain earlier images until recycling; it gains no
//! path access. Never reuse this session for Office, archives, PDF or video.
use super::{lanes::Lanes, native, DEADLINE, MEMORY_BYTES};
use crate::platform::windows_worker_budget::{self, Pool, MAX_THUMBNAIL_SESSIONS};
use crate::utils::preview_protocol::{self, ReplyKind};
use oxyde_preview_protocol::modes::image::{
    FIELDS_KIND, FIELDS_REQUESTS, SESSION_FLAG, SESSION_REQUESTS, THUMBNAIL_REQUESTS,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, OnceLock,
};
use std::{
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::Path,
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::GetCurrentProcess;

static STOPPING: AtomicBool = AtomicBool::new(false);
static SERVICE: OnceLock<Result<Service, String>> = OnceLock::new();
static VIEWER_SERVICE: OnceLock<Result<Service, String>> = OnceLock::new();
static AUDIO_SERVICE: OnceLock<Result<Service, String>> = OnceLock::new();
static FIELDS_SERVICE: OnceLock<Result<Service, String>> = OnceLock::new();
/// The grid's sessions, apart from the tooltips': a hovered image never waits for a folder.
/// Without memory of their own, the first is the tooltips' session.
static THUMBNAIL_SERVICES: [OnceLock<Result<Service, String>>; MAX_THUMBNAIL_SESSIONS] =
    [const { OnceLock::new() }; MAX_THUMBNAIL_SESSIONS];
static THUMBNAIL_LANES: Lanes = Lanes::new();
/// Set by `release_viewer`: its message can find the queue full behind a request.
static VIEWER_RELEASE: AtomicBool = AtomicBool::new(false);
/// The other sessions are only released by their own recycling.
static NO_RELEASE: AtomicBool = AtomicBool::new(false);
pub(super) use oxyde_preview_protocol::modes::image::{
    AUDIO_KIND, AUDIO_THUMBNAIL_KIND, GALLERY_KIND, IMAGE_KIND, THUMBNAIL_KIND, VIEWER_KIND,
};

/// Resource envelope and recycling of one session.
#[derive(Clone, Copy)]
struct Envelope {
    memory: usize,
    deadline: Duration,
    encoded_bytes: u64,
    max_reply: usize,
    idle: Duration,
    max_age: Duration,
    requests: u64,
    pool: Pool,
}

const PREVIEW: Envelope = Envelope {
    memory: MEMORY_BYTES,
    deadline: DEADLINE,
    encoded_bytes: oxyde_preview_protocol::policy::POLICY.encoded_bytes as u64,
    max_reply: preview_protocol::MAX_REPLY,
    idle: Duration::from_secs(15),
    max_age: Duration::from_secs(60),
    requests: SESSION_REQUESTS,
    pool: Pool::Common,
};
const THUMBNAILS: Envelope = Envelope {
    memory: windows_worker_budget::THUMBNAIL_SESSION_BYTES,
    requests: THUMBNAIL_REQUESTS,
    pool: Pool::Grid,
    ..PREVIEW
};
/// Holds the encoded source, decoded pixels and their BGRA copy at once
/// (128 + 256 + 256 MiB). A Viewer is browsed for longer stretches, so its
/// session lives longer; it is released when the Viewer shows other content,
/// leaving the global budget to PDF sessions, players and video previews.
const VIEWER: Envelope = Envelope {
    memory: 1024 * 1024 * 1024,
    deadline: Duration::from_secs(30),
    encoded_bytes: oxyde_preview_protocol::policy::VIEWER_POLICY.encoded_bytes as u64,
    max_reply: preview_protocol::VIEWER_MAX_REPLY,
    idle: Duration::from_secs(60),
    max_age: Duration::from_secs(300),
    requests: SESSION_REQUESTS,
    pool: Pool::Common,
};

const AUDIO: Envelope = Envelope {
    memory: 256 * 1024 * 1024,
    encoded_bytes: u64::MAX, // Lofty seeks over audio data; only embedded pictures are decoded.
    max_reply: 512 * 512 * 4 + 16 * 1024,
    ..PREVIEW
};

/// Parsers read the headers of photos, music, videos and documents, or 64 MiB at most.
const FIELDS: Envelope = Envelope {
    encoded_bytes: u64::MAX,
    max_reply: 256 * 1024,
    requests: FIELDS_REQUESTS,
    ..PREVIEW
};

fn envelope(kind: u8) -> Envelope {
    if kind == VIEWER_KIND {
        VIEWER
    } else if kind == FIELDS_KIND {
        FIELDS
    } else if kind == AUDIO_KIND || kind == AUDIO_THUMBNAIL_KIND {
        AUDIO
    } else {
        PREVIEW
    }
}

struct Request {
    source: super::super::RetainedArchiveSource,
    kind: u8,
    reply: mpsc::Sender<io::Result<Vec<u8>>>,
}
enum Message {
    Request(Request),
    /// Starts the process ahead of the first request.
    Warm,
    /// Ends the process and returns its budget.
    Release,
    Stop,
}
struct Service {
    sender: mpsc::SyncSender<Message>,
    done: Mutex<mpsc::Receiver<()>>,
}

fn service(kind: u8) -> io::Result<&'static Service> {
    let (cell, name, release) = if kind == AUDIO_KIND || kind == AUDIO_THUMBNAIL_KIND {
        (&AUDIO_SERVICE, "audio-cover-session", &NO_RELEASE)
    } else if kind == FIELDS_KIND {
        (&FIELDS_SERVICE, "file-fields-session", &NO_RELEASE)
    } else if kind == VIEWER_KIND {
        (&VIEWER_SERVICE, "image-viewer-session", &VIEWER_RELEASE)
    } else {
        (&SERVICE, "image-preview-session", &NO_RELEASE)
    };
    start_service(cell, name.into(), envelope(kind), release)
}

fn thumbnail_service(lane: usize) -> io::Result<&'static Service> {
    if lane == 0 && !windows_worker_budget::grid_has_own_memory() {
        return service(THUMBNAIL_KIND);
    }
    let name = format!("thumbnail-session-{lane}");
    start_service(&THUMBNAIL_SERVICES[lane], name, THUMBNAILS, &NO_RELEASE)
}

fn start_service(
    cell: &'static OnceLock<Result<Service, String>>,
    name: String,
    envelope: Envelope,
    release: &'static AtomicBool,
) -> io::Result<&'static Service> {
    cell.get_or_init(|| {
        let executable = std::env::current_exe()
            .map_err(|error| error.to_string())?
            .with_file_name("oxyde-image-worker.exe");
        let (sender, requests) = mpsc::sync_channel(1);
        let (done, completion) = mpsc::channel();
        std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                serve_with(requests, &executable, envelope, release);
                let _ = done.send(());
            })
            .map_err(|error| error.to_string())?;
        Ok(Service {
            sender,
            done: Mutex::new(completion),
        })
    })
    .as_ref()
    .map_err(|error| io::Error::other(error.clone()))
}

/// Ends the Viewer's session; the next image or warm-up starts a new one.
pub(super) fn release_viewer() {
    if let Some(Ok(service)) = VIEWER_SERVICE.get() {
        // The flag holds the request even when the message cannot be queued; the
        // message only wakes an idle session sooner.
        VIEWER_RELEASE.store(true, Ordering::Release);
        let _ = service.sender.try_send(Message::Release);
    }
}

/// Prepares the first thumbnail session: the copy of the worker's executable and its
/// first scan by the antivirus then come before the first folder of images.
pub(super) fn warm_thumbnails() {
    if checkpoint().is_ok() {
        if let Ok(service) = thumbnail_service(0) {
            let _ = service.sender.try_send(Message::Warm);
        }
    }
}

/// Prepares the Viewer's session so its first image skips process startup.
pub(super) fn warm_viewer() {
    if checkpoint().is_ok() {
        if let Ok(service) = service(VIEWER_KIND) {
            let _ = service.sender.try_send(Message::Warm);
        }
    }
}

/// The descriptive fields of a file, as the JSON of its `FileMetadata`.
pub(super) fn fields(path: &Path) -> io::Result<Vec<u8>> {
    fields_reply(&run(path, FIELDS_KIND)?)
}

fn fields_reply(bytes: &[u8]) -> io::Result<Vec<u8>> {
    match preview_protocol::decode(bytes)? {
        preview_protocol::Reply::Text(text) => Ok(text.into_bytes()),
        preview_protocol::Reply::Error { detail, .. } => Err(io::Error::other(detail)),
        _ => Err(io::Error::other("Unexpected fields reply")),
    }
}

pub(super) fn run(path: &Path, kind: u8) -> io::Result<Vec<u8>> {
    checkpoint()?;
    let source = crate::platform::platform().retain_archive_source(path)?;
    if source.file.metadata()?.len() > envelope(kind).encoded_bytes {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "Image source exceeds its limit",
        ));
    }
    if kind != THUMBNAIL_KIND && kind != GALLERY_KIND {
        return service(kind)?.request(source, kind);
    }
    let lane = THUMBNAIL_LANES.take(windows_worker_budget::thumbnail_sessions(), &checkpoint)?;
    match thumbnail_service(lane.index)?.request(source, kind) {
        // No memory to spare for another session: the first one takes the file.
        Err(error) if error.kind() == io::ErrorKind::ResourceBusy => {
            let source = crate::platform::platform().retain_archive_source(path)?;
            thumbnail_service(0)?.request(source, kind)
        }
        result => result,
    }
}

impl Service {
    fn request(
        &self,
        source: super::super::RetainedArchiveSource,
        kind: u8,
    ) -> io::Result<Vec<u8>> {
        let (reply, response) = mpsc::channel();
        self.sender
            .send(Message::Request(Request {
                source,
                kind,
                reply,
            }))
            .map_err(|_| io::Error::other("Image session stopped"))?;
        response
            .recv()
            .map_err(|_| io::Error::other("Image session stopped"))?
    }
}

pub(super) fn checkpoint() -> io::Result<()> {
    if STOPPING.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Image session shutting down",
        ));
    }
    super::super::windows_resource_pressure::check()
}

#[cfg(test)]
fn serve(requests: mpsc::Receiver<Message>, executable: &Path) {
    serve_with(requests, executable, PREVIEW, &NO_RELEASE)
}

fn serve_with(
    requests: mpsc::Receiver<Message>,
    executable: &Path,
    envelope: Envelope,
    release: &AtomicBool,
) {
    let mut session: Option<Session> = None;
    loop {
        if STOPPING.load(Ordering::Acquire) {
            break;
        }
        // A borrowed session gives its memory back soon after another worker asks for it.
        let wait = if session.is_some() && envelope.pool == Pool::Grid {
            Duration::from_millis(200)
        } else {
            Duration::from_secs(1)
        };
        match requests.recv_timeout(wait) {
            Ok(Message::Request(request)) => {
                let started = Instant::now();
                let result = (|| {
                    checkpoint()?;
                    if session.as_mut().is_some_and(|session| !session.reusable()) {
                        session = None;
                    }
                    if session.is_none() {
                        session = Some(Session::start_with(executable, started, envelope)?);
                    }
                    session.as_mut().unwrap().request(
                        &request.source.file,
                        request.kind,
                        started,
                        envelope.deadline,
                    )
                })();
                // Even a well-framed decoder error discards its process. A later
                // request starts fresh; never retry a failing file locally.
                if result.is_err()
                    || session
                        .as_ref()
                        .is_some_and(|session| session.requests >= envelope.requests)
                {
                    session = None;
                }
                log::debug!("Image session request completed in {:?}", started.elapsed());
                let _ = request.reply.send(result);
            }
            Ok(Message::Warm) => {
                if session.as_mut().is_some_and(|session| !session.reusable()) {
                    session = None;
                }
                if session.is_none() && checkpoint().is_ok() {
                    session = Session::start_with(executable, Instant::now(), envelope).ok();
                }
            }
            Ok(Message::Release) => session = None,
            Ok(Message::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let must_end = |session: &mut Session| {
                    let rest = session.last_used.elapsed();
                    !session.reusable()
                        || windows_worker_budget::rested_must_yield(envelope.pool, rest)
                };
                if session.as_mut().is_some_and(must_end) || checkpoint().is_err() {
                    session = None;
                }
            }
        }
        if release.swap(false, Ordering::AcqRel) || windows_worker_budget::must_yield(envelope.pool)
        {
            session = None;
        }
    }
    // Worker::drop kills/reaps the child before deleting its private runtime.
    drop(session);
}

pub(super) fn shutdown() {
    STOPPING.store(true, Ordering::Release);
    let services: Vec<_> = [&SERVICE, &VIEWER_SERVICE, &AUDIO_SERVICE, &FIELDS_SERVICE]
        .into_iter()
        .chain(&THUMBNAIL_SERVICES)
        .filter_map(|cell| cell.get()?.as_ref().ok())
        .collect();
    for service in &services {
        let _ = service.sender.try_send(Message::Stop);
    }
    // One deadline for all: they stop together.
    let deadline = Instant::now() + Duration::from_secs(2);
    for service in services {
        if let Ok(done) = service.done.lock() {
            let left = deadline.saturating_duration_since(Instant::now());
            if done.recv_timeout(left).is_err() {
                log::warn!("Image session cleanup exceeded shutdown deadline; resource job closes on process exit");
            }
        }
    }
}

struct Session {
    worker: super::super::windows_worker_sandbox::Worker,
    output: std::fs::File,
    input: std::fs::File,
    created: Instant,
    last_used: Instant,
    requests: u64,
    envelope: Envelope,
}
impl Session {
    #[cfg(test)]
    fn start(executable: &Path, started: Instant, deadline: Duration) -> io::Result<Self> {
        Self::start_with(
            executable,
            started,
            Envelope {
                deadline,
                ..PREVIEW
            },
        )
    }

    fn start_with(executable: &Path, started: Instant, envelope: Envelope) -> io::Result<Self> {
        let mut command = Command::new(executable);
        command.arg(SESSION_FLAG);
        let checked = || check_deadline(started, envelope.deadline);
        let (worker, output, input) =
            super::super::windows_worker_sandbox::Worker::start_duplex_in(
                command,
                envelope.pool,
                envelope.memory,
                &checked,
            )?;
        Ok(Self {
            worker,
            output,
            input,
            created: Instant::now(),
            last_used: Instant::now(),
            requests: 0,
            envelope,
        })
    }

    fn reusable(&mut self) -> bool {
        self.requests < self.envelope.requests
            && self.last_used.elapsed() < self.envelope.idle
            && self.created.elapsed() < self.envelope.max_age
            && matches!(self.worker.child.try_wait(), Ok(None))
    }

    fn request(
        &mut self,
        source: &std::fs::File,
        kind: u8,
        started: Instant,
        deadline: Duration,
    ) -> io::Result<Vec<u8>> {
        check_deadline(started, deadline)?;
        if self.requests >= self.envelope.requests || self.worker.child.try_wait()?.is_some() {
            return Err(io::Error::other("Image session no longer available"));
        }
        if available(&self.output)? != 0 {
            return Err(io::Error::other("Unsolicited image session reply"));
        }
        let handle = self.grant_source(source)?;
        self.requests += 1;
        let id = self.requests;
        let mut request = [0; 17];
        request[..8].copy_from_slice(&id.to_le_bytes());
        request[8..16].copy_from_slice(&(handle.0 as usize as u64).to_le_bytes());
        request[16] = kind;
        // At most 240 * 17 bytes are ever written to this >=4KiB pipe. Even a
        // compromised child refusing to read cannot fill it and block the parent.
        self.input.write_all(&request)?;
        let mut header = [0; 12];
        self.read_exact(&mut header, started, deadline)?;
        let length = reply_length_within(header, id, self.envelope.max_reply)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).map_err(io::Error::other)?;
        bytes.resize(length, 0);
        self.read_exact(&mut bytes, started, deadline)?;
        let limits = if kind == VIEWER_KIND {
            preview_protocol::VIEWER
        } else if kind == AUDIO_KIND || kind == AUDIO_THUMBNAIL_KIND {
            let side = if kind == AUDIO_THUMBNAIL_KIND {
                128
            } else {
                512
            };
            preview_protocol::Limits {
                side,
                pixels: (side * side * 4) as usize,
            }
        } else {
            preview_protocol::PREVIEW
        };
        // Checked without copying the pixels: the caller decodes the reply.
        match preview_protocol::reply_kind_with(&bytes, limits)? {
            ReplyKind::Text(false) if kind == FIELDS_KIND => {}
            ReplyKind::Images(frames) if kind != FIELDS_KIND => {
                if (kind == AUDIO_KIND || kind == AUDIO_THUMBNAIL_KIND) && frames != 1 {
                    return Err(io::Error::other("Unexpected audio cover frame count"));
                }
            }
            ReplyKind::Text(true) if kind == AUDIO_KIND || kind == AUDIO_THUMBNAIL_KIND => {}
            // Return the typed error to the UI while ensuring the session is
            // recycled before another document is granted to it.
            ReplyKind::Error => self.requests = self.envelope.requests,
            _ => return Err(io::Error::other("Unexpected image session reply")),
        }
        self.last_used = Instant::now();
        Ok(bytes)
    }

    fn grant_source(&self, source: &std::fs::File) -> io::Result<HANDLE> {
        let mut handle = HANDLE::default();
        // Source was retained read-only by Platform. No additional rights, no
        // inheritance, and no parent-process handle is granted to the decoder.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                HANDLE(source.as_raw_handle()),
                HANDLE(self.worker.child.as_raw_handle()),
                &mut handle,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .map_err(native)?;
        Ok(handle)
    }

    fn read_exact(
        &mut self,
        mut bytes: &mut [u8],
        started: Instant,
        deadline: Duration,
    ) -> io::Result<()> {
        while !bytes.is_empty() {
            check_deadline(started, deadline)?;
            super::super::windows_resource_pressure::check_worker(HANDLE(
                self.worker.child.as_raw_handle(),
            ))?;
            let count = available(&self.output)?.min(bytes.len());
            if count > 0 {
                let read = self.output.read(&mut bytes[..count])?;
                if read == 0 {
                    return Err(io::Error::other("Image session output closed"));
                }
                bytes = &mut bytes[read..];
            } else if self.worker.child.try_wait()?.is_some() {
                return Err(io::Error::other("Image session exited before its reply"));
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
fn reply_length(header: [u8; 12], expected: u64) -> io::Result<usize> {
    reply_length_within(header, expected, preview_protocol::MAX_REPLY)
}

fn reply_length_within(header: [u8; 12], expected: u64, max_reply: usize) -> io::Result<usize> {
    let id = u64::from_le_bytes(header[..8].try_into().unwrap());
    let length = u32::from_le_bytes(header[8..].try_into().unwrap()) as usize;
    if id != expected || length == 0 || length > max_reply {
        Err(io::Error::other("Invalid image session frame"))
    } else {
        Ok(length)
    }
}

fn check_deadline(started: Instant, deadline: Duration) -> io::Result<()> {
    checkpoint()?;
    if started.elapsed() >= deadline {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "PreviewWorkerTimeout: Image session exceeded its deadline",
        ))
    } else {
        Ok(())
    }
}
fn available(output: &std::fs::File) -> io::Result<usize> {
    let mut count = 0;
    unsafe {
        PeekNamedPipe(
            HANDLE(output.as_raw_handle()),
            None,
            0,
            None,
            Some(&mut count),
            None,
        )
    }
    .map_err(native)?;
    Ok(count as usize)
}

#[cfg(test)]
#[path = "image_session/tests/image_session.rs"]
mod tests;

#[cfg(test)]
#[path = "image_session/tests/audio.rs"]
mod audio_tests;

#[cfg(feature = "test-support")]
pub fn with_fields_session(
    executable: &Path,
    check: impl FnOnce(&mut dyn FnMut(&Path) -> Vec<u8>),
) {
    use windows::Win32::System::Threading::GetProcessId;
    let mut session = Session::start_with(executable, Instant::now(), FIELDS).unwrap();
    let process = HANDLE(session.worker.child.as_raw_handle());
    let pid = unsafe { GetProcessId(process) };
    let mut read = |path: &Path| -> Vec<u8> {
        let file = std::fs::File::open(path).unwrap();
        let reply = session.request(&file, FIELDS_KIND, Instant::now(), DEADLINE);
        fields_reply(&reply.unwrap()).unwrap()
    };
    check(&mut read);
    assert_eq!(unsafe { GetProcessId(process) }, pid);
    assert!(session.reusable());
}
