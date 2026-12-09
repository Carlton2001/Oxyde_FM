use super::{folder_text, size_in_bytes};

#[test]
fn folder_text_drops_a_completion_separator_but_keeps_roots() {
    let sep = std::path::MAIN_SEPARATOR;
    assert_eq!(
        folder_text(&format!(" {sep}a{sep}b{sep} ")),
        format!("{sep}a{sep}b")
    );
    #[cfg(windows)]
    assert_eq!(folder_text("C:\\"), "C:\\");
    #[cfg(unix)]
    assert_eq!(folder_text("/"), "/");
}

#[test]
fn size_bounds_accept_decimal_units_and_reject_overflow() {
    assert_eq!(size_in_bytes("1,5", 1), Ok(Some(1536)));
    assert_eq!(size_in_bytes("1.5", 2), Ok(Some(1572864)));
    assert_eq!(size_in_bytes("", 1), Ok(None));
    assert!(size_in_bytes("-1", 1).is_err());
    assert!(size_in_bytes("18446744073709551615", 1).is_err());
}
