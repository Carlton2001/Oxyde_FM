//! A picture offered to other applications.

/// The same picture as a file and as pixels: a platform offers the forms its
/// applications read.
pub struct ClipboardImage<'a> {
    pub png: &'a [u8],
    pub width: u32,
    pub height: u32,
    /// Straight alpha, rows from the top without padding.
    pub bgra: &'a [u8],
}
