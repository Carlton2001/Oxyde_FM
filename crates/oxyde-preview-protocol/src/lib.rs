//! Shared preview worker contracts. No file readers, image codecs or process launchers.
//!
//! ```
//! use oxyde_preview_protocol::wire::{decode, Reply};
//! assert!(matches!(decode(b"OXYP1\x03\0\0\0\0")?, Reply::Text(text) if text.is_empty()));
//! # Ok::<(), std::io::Error>(())
//! ```
#![forbid(unsafe_code)]

pub mod audio;
pub mod modes;
pub mod office;
pub mod policy;
pub mod thumbnails;
pub mod wire;
