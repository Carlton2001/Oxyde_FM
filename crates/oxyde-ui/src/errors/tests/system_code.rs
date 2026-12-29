use super::*;

#[test]
fn a_refused_listing_keeps_the_system_code_it_was_given() {
    let message = std::io::Error::from_raw_os_error(5).to_string();
    assert_eq!(system_code(&CommandError::SystemError(message)), Some(5));
    assert_eq!(
        system_code(&CommandError::IoError(
            "Le nom d’utilisateur est incorrect. (os error 1326)".into()
        )),
        Some(1326)
    );
    assert_eq!(
        system_code(&CommandError::IoError("Cancelled".into())),
        None
    );
    if cfg!(windows) {
        assert_eq!(
            system_code(&CommandError::AccessDenied("private".into())),
            Some(5)
        );
    }
}
