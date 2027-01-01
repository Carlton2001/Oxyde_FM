//! PDF pages and their text through PDFium, the engine of Chrome, as poppler does
//! on Linux. Only workers open documents; the parent never decodes a PDF.
use super::PdfPageText;
use crate::models::CommandError;
use image::RgbaImage;
use library::{pdfium, FileAccess, Handle, Pdfium, Rect};
use std::ffi::{c_int, c_ulong, c_void};
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

mod layout;
mod library;
mod text;

pub(super) use layout::{list_sizes, PixelLayout, MAX_LISTED_PAGES, SIZE_BUDGET};

/// PDFium is not thread-safe: an open document holds the engine.
static ENGINE: Mutex<()> = Mutex::new(());
/// Device units of a page's longest side when placing characters, the precision of
/// the 16-bit fractions sent to the parent.
const TEXT_UNITS: f32 = 65_536.0;

pub(super) struct Document {
    pdfium: &'static Pdfium,
    handle: Handle,
    pages: u32,
    // PDFium reads through `access`, and so `file`, until the document is closed.
    _access: Box<FileAccess>,
    _file: Box<File>,
    _engine: MutexGuard<'static, ()>,
}

struct Page<'a> {
    document: &'a Document,
    handle: Handle,
}

impl Drop for Page<'_> {
    fn drop(&mut self) {
        // SAFETY: a page loaded from this live document, closed once.
        unsafe { (self.document.pdfium.FPDF_ClosePage)(self.handle) };
    }
}

impl Page<'_> {
    /// Width and height in points, after the crop box and the page's rotation.
    fn size(&self) -> (f32, f32) {
        let pdfium = self.document.pdfium;
        // SAFETY: a live page.
        unsafe {
            (
                (pdfium.FPDF_GetPageWidthF)(self.handle),
                (pdfium.FPDF_GetPageHeightF)(self.handle),
            )
        }
    }
}

/// `FPDF_FILEACCESS::m_GetBlock`: PDFium never asks past the file's length.
unsafe extern "C" fn read_block(
    file: *mut c_void,
    position: c_ulong,
    buffer: *mut u8,
    size: c_ulong,
) -> c_int {
    // SAFETY: `file` is the document's boxed file and `buffer` holds `size` bytes.
    let (file, buffer) = unsafe {
        (
            &*(file as *const File),
            std::slice::from_raw_parts_mut(buffer, size as usize),
        )
    };
    let mut done = 0;
    while done < buffer.len() {
        match file.seek_read(&mut buffer[done..], u64::from(position) + done as u64) {
            Ok(0) => return 0,
            Ok(read) => done += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return 0,
        }
    }
    1
}

impl Document {
    pub(super) fn open(path: &Path) -> Result<Self, CommandError> {
        let engine = ENGINE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let pdfium = pdfium().map_err(CommandError::Other)?;
        let file = Box::new(File::open(path)?);
        let length = c_ulong::try_from(file.metadata()?.len())
            .map_err(|_| CommandError::Other("PDF is larger than 4 GiB".into()))?;
        let mut access = Box::new(FileAccess {
            length,
            get_block: read_block,
            param: &*file as *const File as *mut c_void,
        });
        // SAFETY: `access` and the file it reads stay alive and unmoved in the boxes
        // until the document is closed.
        let handle = unsafe { (pdfium.FPDF_LoadCustomDocument)(&mut *access, std::ptr::null()) };
        if handle.is_null() {
            // SAFETY: reports the failure of the previous call on this thread.
            let error = unsafe { (pdfium.FPDF_GetLastError)() };
            return Err(CommandError::Other(open_error(error).into()));
        }
        // SAFETY: a live document.
        let pages = unsafe { (pdfium.FPDF_GetPageCount)(handle) }.max(0) as u32;
        Ok(Self {
            pdfium,
            handle,
            pages,
            _access: access,
            _file: file,
            _engine: engine,
        })
    }

    fn page(&self, index: u32) -> Result<Page<'_>, CommandError> {
        if index >= self.pages {
            return Err(CommandError::Other("PDF page is out of range".into()));
        }
        // SAFETY: an index within the document's pages.
        let handle = unsafe { (self.pdfium.FPDF_LoadPage)(self.handle, index as c_int) };
        if handle.is_null() {
            return Err(CommandError::Other("Cannot load the PDF page".into()));
        }
        Ok(Page {
            document: self,
            handle,
        })
    }

    /// One `width height` line per page, the format the parent parses on both systems.
    pub(super) fn sizes(&self) -> Result<String, CommandError> {
        list_sizes(self.pages.min(MAX_LISTED_PAGES), SIZE_BUDGET, |index| {
            self.page_size(index)
        })
    }

    /// The same as `Page::size`, without parsing the page's content.
    fn page_size(&self, index: u32) -> Result<(f32, f32), CommandError> {
        let mut size = library::Size::default();
        // SAFETY: a live document, which refuses an index out of range, and a writable size.
        let found = unsafe {
            (self.pdfium.FPDF_GetPageSizeByIndexF)(self.handle, index as c_int, &mut size)
        };
        if found == 0 {
            return Err(CommandError::Other("Cannot read the PDF page".into()));
        }
        Ok((size.width, size.height))
    }

    /// Premultiplied BGRA on white, the layout the UI uploads, within `max_side`.
    pub(super) fn render(&self, index: u32, max_side: u32) -> Result<RgbaImage, CommandError> {
        let page = self.page(index)?;
        let (width, height) = page.size();
        let layout = PixelLayout::fit_within(width, height, max_side)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(layout.byte_len).map_err(|error| {
            CommandError::Other(format!("Cannot allocate PDF preview buffer: {error}"))
        })?;
        pixels.resize(layout.byte_len, 0);
        let (columns, rows) = (layout.width as c_int, layout.height as c_int);
        let pdfium = self.pdfium;
        // SAFETY: the bitmap borrows `pixels`, sized for its rows of `columns * 4`
        // bytes, and is destroyed before they are moved.
        unsafe {
            let bitmap = (pdfium.FPDFBitmap_CreateEx)(
                columns,
                rows,
                library::BGRA,
                pixels.as_mut_ptr().cast(),
                columns * 4,
            );
            if bitmap.is_null() {
                return Err(CommandError::Other("Cannot create the PDF bitmap".into()));
            }
            (pdfium.FPDFBitmap_FillRect)(bitmap, 0, 0, columns, rows, 0xFFFF_FFFF);
            (pdfium.FPDF_RenderPageBitmap)(
                bitmap,
                page.handle,
                0,
                0,
                columns,
                rows,
                0,
                library::ANNOTATIONS,
            );
            (pdfium.FPDFBitmap_Destroy)(bitmap);
        }
        RgbaImage::from_raw(layout.width, layout.height, pixels)
            .ok_or_else(|| CommandError::Other("Invalid PDF preview pixel buffer".into()))
    }

    /// The page's text and one box per character, as fractions of the rendered page.
    pub(super) fn text(&self, index: u32) -> Result<PdfPageText, CommandError> {
        let page = self.page(index)?;
        let (width, height) = page.size();
        if !(width > 0.0 && height > 0.0) {
            return Err(CommandError::Other("Invalid PDF page size".into()));
        }
        let pdfium = self.pdfium;
        // The same placement as rendering, on a finer virtual device.
        let scale = TEXT_UNITS / width.max(height);
        let columns = ((width * scale).round() as c_int).max(1);
        let rows = ((height * scale).round() as c_int).max(1);
        let to_device = |x: f32, y: f32| {
            let (mut column, mut row) = (0, 0);
            // SAFETY: a live page and two writable integers.
            let placed = unsafe {
                (pdfium.FPDF_PageToDevice)(
                    page.handle,
                    0,
                    0,
                    columns,
                    rows,
                    0,
                    f64::from(x),
                    f64::from(y),
                    &mut column,
                    &mut row,
                )
            } != 0;
            placed.then_some((column as f32 / columns as f32, row as f32 / rows as f32))
        };
        // SAFETY: a live page; the text page is closed below, before the page.
        let text_page = unsafe { (pdfium.FPDFText_LoadPage)(page.handle) };
        if text_page.is_null() {
            return Err(CommandError::Other(
                "Cannot read the PDF page's text".into(),
            ));
        }
        // SAFETY: a live text page.
        let count = unsafe { (pdfium.FPDFText_CountChars)(text_page) }
            .clamp(0, super::pdf_text::MAX_CHARS as c_int);
        let mut chars = Vec::with_capacity(count as usize);
        for index in 0..count {
            let mut rect = Rect::default();
            // SAFETY: an index below the text page's count.
            let (code, generated, found) = unsafe {
                (
                    (pdfium.FPDFText_GetUnicode)(text_page, index),
                    (pdfium.FPDFText_IsGenerated)(text_page, index) == 1,
                    (pdfium.FPDFText_GetLooseCharBox)(text_page, index, &mut rect) != 0,
                )
            };
            let bounds = found
                .then(|| {
                    Some((
                        to_device(rect.left, rect.top)?,
                        to_device(rect.right, rect.bottom)?,
                    ))
                })
                .flatten()
                .map(|((x1, y1), (x2, y2))| {
                    [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]
                        .map(|side| side.clamp(0.0, 1.0))
                });
            chars.push(text::Char {
                code,
                generated,
                bounds,
            });
        }
        // SAFETY: closed once, before its page.
        unsafe { (pdfium.FPDFText_ClosePage)(text_page) };
        Ok(text::assemble(chars))
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        // SAFETY: no page outlives the document (they borrow it); closed once.
        unsafe { (self.pdfium.FPDF_CloseDocument)(self.handle) };
    }
}

fn open_error(code: c_ulong) -> &'static str {
    match code {
        2 => "Cannot read the PDF",
        3 => "The PDF is damaged or not a PDF",
        library::PASSWORD_ERROR => "The PDF is protected by a password",
        5 => "The PDF uses an unsupported security scheme",
        _ => "Cannot open the PDF",
    }
}

#[cfg(test)]
#[path = "windows_pdfium/tests/document.rs"]
mod tests;
#[cfg(test)]
pub(super) use tests::write_pages;
