//! Office preview and Viewer share text framing. Search has a smaller,
//! complete-or-error response and preserves the worker's limit status.
use crate::wire::{self, Reply};
use oxyde_core::models::CommandError;
use std::io;

pub fn reply<F>(parsed: Result<String, CommandError>) -> Reply<F> {
    match parsed {
        Ok(text) => Reply::Text(text),
        Err(error) => Reply::Error {
            limit: false,
            detail: error.to_string(),
        },
    }
}

pub fn decode_preview(bytes: &[u8]) -> Result<String, CommandError> {
    decode_text(bytes, "Unexpected Office preview reply")
}

pub fn decode_document(bytes: &[u8]) -> Result<String, CommandError> {
    decode_text(bytes, "Unexpected preview worker reply")
}

fn decode_text(bytes: &[u8], unexpected: &str) -> Result<String, CommandError> {
    match wire::decode(bytes)? {
        Reply::Text(text) => Ok(text),
        Reply::Error { detail, .. } => Err(CommandError::Other(detail)),
        _ => Err(CommandError::Other(unexpected.into())),
    }
}

pub mod search {
    use super::*;

    /// Both the supervisor (including admission) and the confined reader bound search.
    pub const DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);
    pub const MAX_TEXT: usize = 8 * 1024 * 1024;
    pub const MAX_SOURCE: u64 = 128 * 1024 * 1024;
    pub const MAX_REPLY: usize = MAX_TEXT + 4096;

    pub fn reply<F>(parsed: io::Result<String>) -> Reply<F> {
        match parsed {
            Ok(text) => Reply::Text(text),
            Err(error) => Reply::Error {
                limit: error.kind() == io::ErrorKind::FileTooLarge,
                detail: error.to_string(),
            },
        }
    }

    /// The two supervisors historically report different errors for an
    /// unexpected but well-formed response. Framing errors propagate unchanged.
    pub fn decode(bytes: &[u8], unexpected: fn() -> io::Error) -> io::Result<String> {
        match wire::decode(bytes)? {
            Reply::Text(text) if text.len() <= MAX_TEXT => Ok(text),
            Reply::Error { limit, detail } => Err(io::Error::new(
                if limit {
                    io::ErrorKind::FileTooLarge
                } else {
                    io::ErrorKind::InvalidData
                },
                detail,
            )),
            _ => Err(unexpected()),
        }
    }
}

#[cfg(test)]
#[path = "office/tests/replies.rs"]
mod tests;
