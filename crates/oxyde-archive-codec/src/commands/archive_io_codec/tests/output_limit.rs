//! An archive that grows past what it may take names this limit, whatever library writes it.
use super::*;
use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
use oxyde_archive_protocol::utils::archive_io_failure::{checked_failure, error_frame};
use oxyde_archive_protocol::utils::archive_io_protocol::encode_memory;

fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x1234_5678u32;
    let next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    };
    std::iter::repeat_with(next).take(size).collect()
}

#[test]
fn an_archive_past_its_limit_names_it_in_every_format() {
    let content = noise(1_500_000);
    for format in [
        Format::Zip,
        Format::SevenZip,
        Format::Tar,
        Format::TarGz,
        Format::TarXz,
        Format::TarBz2,
        Format::TarZst,
        Format::TarLz4,
    ] {
        for password in [None, ArchiveSecret::new("correct horse".into())] {
            if password.is_some() && !matches!(format, Format::Zip | Format::SevenZip) {
                continue;
            }
            // Reached at once, among the blocks, and as the archive is closed.
            for limit in [40, 600_000, 1_499_000] {
                let mut broker = Broker::new();
                let size = content.len() as u64;
                broker.metadata = vec![empty_entry(0, "noise.bin".into(), false, size)];
                broker.sources.insert(0, content.clone());
                let operation = Operation::Encode {
                    format,
                    quality: Quality::Fast,
                    entries: 1,
                    output_limit: limit,
                    memory: encode_memory(format),
                    password: password.clone(),
                    comment: Vec::new(),
                    limits: limits(size),
                };
                let told = format!("{format:?} {limit} {}", password.is_some());
                let result = run(Arc::new(Mutex::new(broker)), operation.clone());
                let frame = error_frame(&result.expect_err(&told));
                let shown = checked_failure(&frame, &operation).to_string();
                let kind = ArchiveLimitKind::EncodedBytes;
                let expected = ArchiveLimitFailure { kind, limit };
                let found = ArchiveLimitFailure::from_message(&shown);
                assert_eq!(found, Some(expected), "{told}: {shown} {frame:?}");
            }
        }
    }
}
