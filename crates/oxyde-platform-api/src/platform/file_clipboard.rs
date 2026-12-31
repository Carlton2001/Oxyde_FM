//! File clipboard domain: copy or cut a selection of files, then paste it elsewhere.

/// An image as an application offers it.
pub enum ClipboardPicture {
    /// A PNG file.
    Png(Vec<u8>),
    /// A device-independent bitmap: a BMP file without its file header.
    Bitmap(Vec<u8>),
}

/// Calls may block on the system clipboard: run them on a background worker.
pub trait FileClipboard: Send + Sync {
    /// Transfers selected file paths; `cut` asks the paste to move them. Returns whether
    /// the interface must also write the paths as text: the platform could not offer
    /// them to other applications itself.
    fn set_files(&self, paths: Vec<String>, cut: bool) -> Result<bool, String>;
    /// Whether the text the interface writes also carries the files themselves, which
    /// the interface's clipboard offers other applications in their formats.
    fn interface_offers_files(&self, _paths: &[String]) -> bool {
        false
    }
    /// Reads file paths and their copy/move intent. `text` is the system clipboard's
    /// text: files offered only as text give way to text copied elsewhere since.
    fn get_files(&self, text: Option<String>) -> Result<(Vec<String>, bool), String>;
    /// Checks whether files are offered, without opening or reading the clipboard.
    /// Paste must still validate its payload.
    fn has_file_format(&self) -> bool;
    /// The clipboard types in which other applications offer files that `get_files`
    /// reads, when the interface's clipboard knows offered types without reading them.
    fn external_files_types(&self) -> &'static [&'static str] {
        &[]
    }
    /// Whether reading the interface's clipboard waits for its owner (X11): then even its
    /// text is read on a worker, through the clipboard's source.
    fn interface_reads_block(&self) -> bool {
        false
    }
    /// Files among clipboard data the interface reads itself, when `get_files` gave none:
    /// `read` gives the data of one of `types`.
    fn files_offered(
        &self,
        _types: &[String],
        _read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Option<(Vec<String>, bool)> {
        None
    }
    /// Hands the paste to the system when it offers files Oxyde cannot copy itself
    /// (virtual files, paths not written yet). Returns whether it did.
    fn paste_with_system(&self, _target: &str) -> Result<bool, String> {
        Ok(false)
    }
    /// Whether `image` has one to give, without opening or reading the clipboard. Never
    /// where the interface's clipboard knows the offered types: it reads the image itself.
    fn has_image_format(&self) -> bool {
        false
    }
    /// The image the clipboard holds with neither files nor text beside it, of at most
    /// `limit` bytes, unchecked. The error's kind is `TimedOut` for a clipboard another
    /// application keeps open and `FileTooLarge` beyond the limit.
    fn image(&self, _limit: usize) -> std::io::Result<Option<ClipboardPicture>> {
        Ok(None)
    }
}
