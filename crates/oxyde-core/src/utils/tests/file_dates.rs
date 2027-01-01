use super::kept_where_supported;
use std::io::{Error, ErrorKind};

#[test]
fn only_a_volume_without_dates_is_excused() {
    assert!(kept_where_supported(Ok(())).is_ok());
    let refused = kept_where_supported(Err(ErrorKind::PermissionDenied.into()));
    assert_eq!(refused.unwrap_err().kind(), ErrorKind::PermissionDenied);
    // What the FUSE folder of GVfs answers for MTP: `EOPNOTSUPP`.
    #[cfg(target_os = "linux")]
    assert!(kept_where_supported(Err(Error::from_raw_os_error(95))).is_ok());
    #[cfg(not(target_os = "linux"))]
    assert!(kept_where_supported(Err(Error::from(ErrorKind::Unsupported))).is_ok());
}

/// What a volume without owners answers for every file, when it is mounted writable by all.
#[cfg(unix)]
#[test]
fn a_file_of_another_user_keeps_its_dates_without_an_error() {
    use super::{apply, kept_for_owner};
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
    assert!(!kept_for_owner(
        &foreign,
        &ErrorKind::PermissionDenied.into()
    ));
}
