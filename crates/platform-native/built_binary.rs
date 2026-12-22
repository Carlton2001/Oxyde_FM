//! Test and benchmark executables selected by Cargo, never searched for on disk.
use std::path::PathBuf;

pub(crate) fn path(name: &str) -> PathBuf {
    let key = match name {
        "oxyde" => "OXYDE_TEST_OXYDE",
        "oxyde-image-worker" => "OXYDE_TEST_IMAGE_WORKER",
        "oxyde-archive-list-worker" => "OXYDE_TEST_ARCHIVE_LIST_WORKER",
        "oxyde-archive-io-worker" => "OXYDE_TEST_ARCHIVE_IO_WORKER",
        _ => panic!("Unknown test executable {name}"),
    };
    let path = PathBuf::from(std::env::var_os(key).unwrap_or_default());
    let expected = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    assert!(
        path.is_absolute() && path.is_file() && path.file_name() == Some(expected.as_ref()),
        "Missing or invalid {key} ({path:?}). Run via scripts/test_workers.py"
    );
    path
}
