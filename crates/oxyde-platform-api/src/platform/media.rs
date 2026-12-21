use super::*;
/// Image and reply buffers belong to the caller. Keeping these generic prevents
/// Cargo feature unification from pulling image codecs into the platform contract.
pub trait MediaPlatform<I, R>: Platform {
    /// Blocking native session. Call only on a background worker; cancellation stops its process.
    fn play_viewer_media(
        &self,
        _path: &std::path::Path,
        _control: &viewer_media::ViewerMediaControl<I>,
    ) -> std::io::Result<()>;
    #[doc(hidden)]
    fn decode_preview_worker(&self, _mode: &str, _path: &std::path::Path) -> R;
    #[doc(hidden)]
    fn decode_video_worker(
        &self,
        _path: String,
        _on_frame: &mut dyn FnMut(I, std::time::Duration) -> bool,
    ) -> Result<(), crate::models::CommandError>;
    fn stream_preview_worker(
        &self,
        _path: &std::path::Path,
        _on_frame: &mut dyn FnMut(I, std::time::Duration) -> bool,
        _cancelled: &dyn Fn() -> bool,
    ) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Video preview worker unavailable",
        ))
    }
    /// Load native icons on a background worker.
    fn file_icon(&self, path: String, large: bool) -> Result<I, String>;
    fn thumbnail(&self, path: String) -> Result<I, crate::models::CommandError>;
    fn office_thumbnail(&self, path: String) -> Result<I, crate::models::CommandError>;
    fn pdf_thumbnail(&self, path: String) -> Result<I, crate::models::CommandError>;
    fn pdf_grid_thumbnail(&self, path: String) -> Result<I, crate::models::CommandError>;
    fn video_frames(
        &self,
        path: String,
        on_frame: Box<dyn FnMut(I, std::time::Duration) -> bool + Send>,
        cancelled: Box<dyn Fn() -> bool + Send>,
    ) -> Result<(), crate::models::CommandError>;
    /// The grid's video frame, at two seconds or the first of a shorter video.
    fn video_grid_thumbnail(&self, path: String) -> Result<I, crate::models::CommandError>;
    /// Cover-only requests use a reusable codec session and raw, bounded pixels.
    fn audio_cover(&self, path: &std::path::Path, thumbnail: bool) -> std::io::Result<Option<I>>;
    /// Opens a PDF once for the Viewer; pages are then rendered on request.
    fn open_pdf_session(
        &self,
        _path: &std::path::Path,
    ) -> Result<Box<dyn PdfSession<I>>, crate::models::CommandError>;
    #[cfg(target_os = "windows")]
    fn shell_new_menu(&self, folder: &str, icons: bool) -> Result<Vec<ShellNewEntry<I>>, String>;
}
/// An open Viewer PDF. Rendering blocks; call it on a background job.
pub trait PdfSession<I>: Send {
    /// Release the native document even while obsolete render references remain.
    /// Called off the UI thread after cancelling pending page requests.
    fn close(&mut self) -> Result<(), crate::models::CommandError> {
        Ok(())
    }
    /// Page sizes in document order; only their ratios are meaningful.
    fn sizes(&self) -> &[(f32, f32)];
    fn page(&mut self, index: u32) -> Result<I, crate::models::CommandError>;
    /// Whether `text` can tell where each character of a page sits.
    fn has_text(&self) -> bool {
        false
    }
    fn text(&mut self, _index: u32) -> Result<PdfPageText, crate::models::CommandError> {
        Err(crate::models::CommandError::Other(
            "PDF text is unavailable on this platform".into(),
        ))
    }
}

/// The text of a PDF page and the box of each of its characters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfPageText {
    pub text: String,
    /// One box per character of `text`, in order, as fractions of the rendered page:
    /// left, top, right, bottom.
    pub boxes: Vec<[f32; 4]>,
}
