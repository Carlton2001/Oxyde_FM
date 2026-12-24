use super::moves_by_items;
use std::io::{Error, ErrorKind};

#[test]
fn only_a_refusal_of_the_system_that_leaves_the_folder_there_opens_it() {
    const NOT_FOUND: i32 = 3;
    const ACCESS_DENIED: i32 = 5;
    const NOT_SAME_DEVICE: i32 = 17;
    const SHARING_VIOLATION: i32 = 32;
    const ALREADY_EXISTS: i32 = 183;
    const CLOUD_FILE_NOT_SUPPORTED: i32 = 396;
    for (code, opened) in [
        (ACCESS_DENIED, true),
        (NOT_SAME_DEVICE, true),
        (SHARING_VIOLATION, true),
        (CLOUD_FILE_NOT_SUPPORTED, true),
        (NOT_FOUND, false),
        (ALREADY_EXISTS, false),
    ] {
        let error = Error::from_raw_os_error(code);
        assert_eq!(moves_by_items(&error), opened, "{error}");
    }
    // A stop, a taken name or a changed folder, reported by Oxyde itself.
    assert!(!moves_by_items(&Error::other("Operation cancelled")));
    assert!(!moves_by_items(&Error::new(
        ErrorKind::AlreadyExists,
        "Rename target already exists"
    )));
}
