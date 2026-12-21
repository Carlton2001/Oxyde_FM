//! Portable preview readers. Process supervision and presentation stay with callers.
//!
//! Reject short BGRA buffers even when the renderer reports valid dimensions.
//! ```
//! use oxyde_preview::{svg, utils::image_preview_decode::{PreviewError, POLICY}};
//! let frames = svg::decode(b"<svg/>", POLICY,
//!     |_, _| Ok::<_, &str>(([0_u8; 3], 1, 1)), |image| Some(image));
//! assert!(matches!(frames, Err(PreviewError::Decode(message)) if message == "Invalid SVG pixel buffer"));
//! ```
pub mod svg;
pub mod thumbnails;
pub mod utils;
