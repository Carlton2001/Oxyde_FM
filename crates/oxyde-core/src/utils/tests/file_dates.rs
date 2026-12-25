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
