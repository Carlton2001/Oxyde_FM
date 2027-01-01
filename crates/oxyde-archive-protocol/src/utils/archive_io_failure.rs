//! A worker's reported failure, turned into the parent's typed errors. Its limits are
//! accepted only if they are the ones the parent gave it.
use crate::models::error::{
    ArchiveLimitFailure, ArchiveLimitKind, ArchivePasswordFailure, ArchiveSourceConflict,
};
use crate::utils::archive_io_protocol::{
    invalid, FailureKind, Frame, Message, Operation, MAX_ERROR,
};
use std::io;

pub fn error_frame(error: &crate::models::CommandError) -> Frame {
    let detail = error.to_string();
    let (cause, limit) = if let crate::models::CommandError::ArchivePassword(failure) = error {
        (
            match failure {
                ArchivePasswordFailure::Required => FailureKind::PasswordRequired,
                ArchivePasswordFailure::Wrong => FailureKind::PasswordWrong,
            },
            0,
        )
    } else if let Some(failure) = ArchiveLimitFailure::from_message(&detail) {
        (
            match failure.kind {
                ArchiveLimitKind::Bytes => FailureKind::Bytes,
                ArchiveLimitKind::SourceBytes => FailureKind::SourceBytes,
                ArchiveLimitKind::EncodedBytes => FailureKind::EncodedBytes,
                ArchiveLimitKind::Entries => FailureKind::Entries,
                ArchiveLimitKind::Depth => FailureKind::Depth,
                ArchiveLimitKind::Seconds => FailureKind::Seconds,
                ArchiveLimitKind::Decoded => FailureKind::Decoded,
                // The parent's own: a worker keeps no file, and no target.
                ArchiveLimitKind::OpenFiles | ArchiveLimitKind::LinkTargets => FailureKind::Worker,
            },
            failure.limit,
        )
    } else if ArchiveSourceConflict::from_message(&detail) {
        (FailureKind::SourceChanged, 0)
    } else {
        (FailureKind::Corrupt, 0)
    };
    let mut end = detail.len().min(MAX_ERROR);
    while !detail.is_char_boundary(end) {
        end -= 1;
    }
    Frame::new(Message::Failure {
        cause,
        limit,
        detail: detail[..end].to_owned(),
    })
}

pub fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Operation cancelled")
}
fn failure(frame: &Frame) -> io::Error {
    let Message::Failure {
        cause,
        limit,
        detail,
    } = &frame.message
    else {
        return invalid();
    };
    let kind = match cause {
        FailureKind::Bytes => Some(ArchiveLimitKind::Bytes),
        FailureKind::SourceBytes => Some(ArchiveLimitKind::SourceBytes),
        FailureKind::EncodedBytes => Some(ArchiveLimitKind::EncodedBytes),
        FailureKind::Entries => Some(ArchiveLimitKind::Entries),
        FailureKind::Depth => Some(ArchiveLimitKind::Depth),
        FailureKind::Seconds => Some(ArchiveLimitKind::Seconds),
        FailureKind::Decoded => Some(ArchiveLimitKind::Decoded),
        _ => None,
    };
    if let Some(kind) = kind {
        return io::Error::new(
            if kind == ArchiveLimitKind::Seconds {
                io::ErrorKind::TimedOut
            } else {
                io::ErrorKind::InvalidData
            },
            ArchiveLimitFailure {
                kind,
                limit: *limit,
            },
        );
    }
    match cause {
        FailureKind::SourceChanged => io::Error::other(ArchiveSourceConflict),
        FailureKind::Cancelled => cancelled(),
        FailureKind::PasswordRequired => ArchivePasswordFailure::Required.into(),
        FailureKind::PasswordWrong => ArchivePasswordFailure::Wrong.into(),
        FailureKind::Corrupt | FailureKind::Unsupported | FailureKind::Worker => {
            log::warn!("Archive codec failure: {detail:?}");
            io::Error::other(crate::models::error::ArchiveProcessingFailure)
        }
        _ => invalid(),
    }
}

pub fn checked_failure(frame: &Frame, operation: &Operation) -> io::Error {
    let error = failure(frame);
    let Some(mut value) = ArchiveLimitFailure::from_message(&error.to_string()) else {
        return error;
    };
    let (limits, output) = match operation {
        Operation::Decode { limits, .. } => (limits, None),
        Operation::Encode {
            limits,
            output_limit,
            ..
        } => (limits, Some(*output_limit)),
    };
    let expected = match value.kind {
        ArchiveLimitKind::Bytes | ArchiveLimitKind::SourceBytes => limits.bytes,
        ArchiveLimitKind::EncodedBytes => match output {
            Some(value) => value,
            None => return invalid(),
        },
        ArchiveLimitKind::Entries => limits.entries,
        ArchiveLimitKind::Depth => limits.depth,
        ArchiveLimitKind::Seconds => limits.seconds,
        ArchiveLimitKind::Decoded => match limits
            .entries
            .checked_mul(4096)
            .and_then(|n| limits.decoded.checked_add(n))
        {
            Some(value) => value,
            None => return invalid(),
        },
        ArchiveLimitKind::OpenFiles | ArchiveLimitKind::LinkTargets => return invalid(),
    };
    if value.limit != expected || (value.kind == ArchiveLimitKind::SourceBytes && output.is_none())
    {
        return invalid();
    }
    if value.kind == ArchiveLimitKind::Bytes && output.is_some() {
        value.kind = ArchiveLimitKind::SourceBytes;
    }
    io::Error::new(error.kind(), value)
}

#[cfg(test)]
#[path = "archive_io_failure/tests/limits.rs"]
mod tests;
