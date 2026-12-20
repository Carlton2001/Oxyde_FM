//! Archive readers and writers for open sources and brokered streams.
//!
//! A decoder refuses a foreign prefix before returning a stream.
//! ```
//! use oxyde_archive_codec::utils::archive_codec::{decoder, Codec};
//! assert!(decoder(Codec::Gzip, &b"plain text"[..]).is_err());
//! ```
use oxyde_core::models;

pub mod commands;
pub mod utils;
