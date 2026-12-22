//! Historical worker entry point and disk-backed codec fixtures.
#[cfg(test)]
use crate::{
    models::CommandError,
    utils::{
        archive_io_protocol::{invalid, Entry, Format, Frame, Limits, Message, Operation, Quality},
        archive_io_stream::Exchange,
    },
};
pub use oxyde_archive_codec::commands::archive_io_codec::run;
#[cfg(test)]
pub(crate) use oxyde_archive_codec::commands::archive_io_codec::zip_time;
#[cfg(test)]
use std::io::{self, Seek, Write};

#[cfg(test)]
fn empty_entry(id: u64, name: String, directory: bool, size: u64) -> Entry {
    Entry {
        id,
        name,
        directory,
        size: if directory { 0 } else { size },
        modified: None,
        created: None,
        accessed: None,
        mode: if directory { 0o755 } else { 0o644 },
    }
}
#[cfg(test)]
#[path = "../../../oxyde-integration-tests/tests/support/archive_broker.rs"]
mod broker;

#[cfg(test)]
mod tests {
    use super::broker::*;
    use super::*;
    use crate::utils::archive_io_state::ExtractionState;
    use std::{
        io::Cursor,
        sync::{Arc, Mutex},
    };
    #[test]
    fn iso_uses_the_existing_checked_index_over_a_remote_reader() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("disc.iso");
        super::super::archive::test_iso_image(&path);
        let bytes = std::fs::read(path).unwrap();
        let full = decoded(Format::Iso, bytes.clone(), None, 1024);
        assert!(full.state.as_ref().unwrap().finished());
        assert_eq!(full.extracted.len(), 2);
        let selected = decoded(Format::Iso, bytes, Some("DOCS/README.TXT"), 11);
        assert_eq!(
            selected.extracted.values().collect::<Vec<_>>(),
            vec![&b"ISO content".to_vec()]
        );
    }

    #[test]
    fn targeted_seven_keeps_block_crc_verification_for_unselected_tail() {
        let folder = tempfile::tempdir().unwrap();
        for corrupt in [false, true] {
            let path = folder.path().join("crc.7z");
            super::super::archive_seven_open::block_crc_fixture_with_method(&path, corrupt, 0);
            let bytes = std::fs::read(path).unwrap();
            if corrupt {
                failing_decode(Format::SevenZip, bytes, Some("selected.txt"), 4);
            } else {
                let result = decoded(Format::SevenZip, bytes, Some("selected.txt"), 4);
                assert_eq!(result.extracted.values().next().unwrap(), b"safe");
                assert_eq!(result.extracted.len(), 1);
            }
        }
    }

    mod passwords;
}
#[cfg(test)]
#[path = "archive_io_codec/tests/large_zip.rs"]
mod large_zip_tests;
