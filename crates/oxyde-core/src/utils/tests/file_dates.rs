use super::without_dates;
#[cfg(unix)]
use std::io::Error;
use std::io::ErrorKind;

#[test]
fn only_a_volume_without_dates_is_excused() {
    assert!(!without_dates(&ErrorKind::PermissionDenied.into()));
    // What the FUSE folder of GVfs answers for MTP: `EOPNOTSUPP`.
    #[cfg(target_os = "linux")]
    assert!(without_dates(&Error::from_raw_os_error(95)));
    #[cfg(not(target_os = "linux"))]
    assert!(without_dates(&ErrorKind::Unsupported.into()));
}

/// What a volume without owners answers for every file, when it is mounted writable by all.
#[cfg(unix)]
#[test]
fn a_file_of_another_user_keeps_its_dates_without_an_error() {
    use super::{apply, kept_for_owner, refused as left};
    use std::os::unix::fs::MetadataExt;
    let refused = Error::from_raw_os_error(libc::EPERM);
    let own = tempfile::tempfile().unwrap();
    assert!(!kept_for_owner(&own, &refused));
    let foreign = std::fs::File::open("/etc/passwd").unwrap();
    let status = foreign.metadata().unwrap();
    if status.uid() == own.metadata().unwrap().uid() {
        return;
    }
    let modified = status.modified().unwrap();
    apply(
        &foreign,
        std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH),
    )
    .unwrap();
    assert_eq!(foreign.metadata().unwrap().modified().unwrap(), modified);
    // Told to who wants it.
    let dates = std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH);
    assert!(left(&foreign, dates).unwrap().is_some());
    assert!(left(&own, dates).unwrap().is_none());
    assert!(!kept_for_owner(
        &foreign,
        &ErrorKind::PermissionDenied.into()
    ));
}
