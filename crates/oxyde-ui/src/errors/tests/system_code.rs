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

fn renaming(code: i32) -> CommandError {
    CommandError::from(std::io::Error::from_raw_os_error(code))
}

#[test]
fn a_rename_that_fails_for_another_reason_does_not_blame_the_name() {
    let (refused, read_only, in_use): (&[i32], _, _) = if cfg!(windows) {
        (&[5], 19, 32)
    } else {
        (&[1, 13], 30, 26)
    };
    for code in refused {
        assert_eq!(
            rename_message(&renaming(*code)),
            Message::RenameAccessDenied
        );
    }
    assert_eq!(
        rename_message(&renaming(read_only)),
        Message::SystemErrorReadOnly
    );
    assert_eq!(rename_message(&renaming(in_use)), Message::SystemErrorInUse);
    // The name's own fault.
    assert_eq!(
        rename_message(&CommandError::IoError("Invalid name".into())),
        Message::RenameInvalidName
    );
}

#[test]
fn only_missing_rights_lead_to_an_administrator() {
    assert!(rights_refused(&CommandError::AccessDenied(
        "private".into()
    )));
    let (refused, others) = if cfg!(windows) {
        (vec![5], [19, 32, 53])
    } else {
        (vec![1, 13], [30, 16, 5])
    };
    for code in refused {
        assert!(rights_refused(&renaming(code)), "{code}");
    }
    for code in others {
        assert!(!rights_refused(&renaming(code)), "{code}");
    }
    assert!(!rights_refused(&CommandError::IoError("Cancelled".into())));
    // What the bin gives back to a folder the user may not write in.
    let restore = |code| {
        CommandError::TrashError(
            oxyde_core::models::error::TrashRestoreFailure {
                issue: oxyde_core::models::error::TrashRestoreIssue::Unavailable,
                path: "C:/closed/a".into(),
                detail: format!(
                    "stage=rename_payload: {}",
                    std::io::Error::from_raw_os_error(code)
                ),
            }
            .to_string(),
        )
    };
    assert!(rights_refused(&restore(if cfg!(windows) { 5 } else { 13 })));
    assert!(!rights_refused(&restore(2)));
}
