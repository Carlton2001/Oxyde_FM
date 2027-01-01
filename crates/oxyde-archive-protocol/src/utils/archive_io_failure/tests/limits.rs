use super::*;
use crate::utils::archive_io_protocol::{Format, Limits};

/// Opening a member may decode far more than it holds: a limit of its own.
#[test]
fn the_limit_on_decoded_data_is_the_one_the_worker_was_given() {
    let operation = Operation::Decode {
        format: Format::TarGz,
        source_size: 1,
        selected: Some("a.txt".into()),
        stream_name: None,
        password: None,
        volumes: Vec::new(),
        manifest_only: false,
        repeats: false,
        last_names: false,
        skips: false,
        extras: false,
        limits: Limits {
            entries: 10,
            bytes: 1000,
            depth: 4,
            seconds: 5,
            decoded: 8000,
        },
    };
    let told = |limit| {
        let frame = Frame::new(Message::Failure {
            cause: FailureKind::Decoded,
            limit,
            detail: String::new(),
        });
        ArchiveLimitFailure::from_message(&checked_failure(&frame, &operation).to_string())
    };
    let limit = 8000 + 10 * 4096;
    let kind = ArchiveLimitKind::Decoded;
    assert_eq!(told(limit), Some(ArchiveLimitFailure { kind, limit }));
    assert_eq!(told(1000 + 10 * 4096), None);
}
