use super::*;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_NOT_READY};

#[test]
fn only_the_refusal_of_bitlocker_tells_a_locked_drive() {
    // As the file functions report it, through the last error.
    let refusal = windows::core::Error::from(windows::core::HRESULT::from_win32(0x8031_0000));
    assert!(is_locked(&refusal));
    for other in [ERROR_ACCESS_DENIED, ERROR_NOT_READY] {
        assert!(!is_locked(&other.to_hresult().into()));
    }
}

#[test]
fn only_a_drive_letter_opens_the_window() {
    for path in [r"\\server\share", "", "::{phone}"] {
        assert!(matches!(
            open_unlock_window(path),
            Err(VolumeError::Other(_))
        ));
    }
}
