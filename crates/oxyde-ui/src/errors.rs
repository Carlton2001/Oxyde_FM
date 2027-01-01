use crate::i18n::Message;
use oxyde_core::models::CommandError;

/// `error` as `format::error_detail` words it: a report without room starts with its mark.
fn plain(error: &CommandError) -> String {
    match error {
        CommandError::IoError(detail)
            if oxyde_core::models::error::NotEnoughSpace::from_message(detail).is_some() =>
        {
            detail.clone()
        }
        _ => error.to_string(),
    }
}

pub fn undo_failure(error: &CommandError) -> (Message, String) {
    if let CommandError::HistoryRename(failure) = error {
        let message = match failure.issue {
            oxyde_core::models::error::HistoryIdentityIssue::Changed => Message::UndoRenameChanged,
            oxyde_core::models::error::HistoryIdentityIssue::Unverified => {
                Message::UndoRenameUnverified
            }
        };
        return (message, failure.path.clone());
    }
    if let CommandError::HistoryMove(failure) = error {
        use oxyde_core::models::error::HistoryMoveIssue as Issue;
        let message = match failure.issue {
            Issue::Changed => Message::UndoMoveChanged,
            Issue::Unverified => Message::UndoMoveUnverified,
            Issue::Conflict | Issue::Incomplete => Message::UndoFailed,
        };
        return (message, failure.detail.clone());
    }
    if let CommandError::HistoryCopy(failure) = error {
        if failure.issue == oxyde_core::models::error::HistoryCopyIssue::OnlyCopy {
            return (Message::UndoCopyLast, failure.path.clone());
        }
    }
    if let CommandError::HistoryUndoRecovery(failure) = error {
        return (Message::UndoRecoveryIncomplete, failure.locations.clone());
    }

    if let CommandError::LinkHistory(failure) = error {
        use oxyde_core::models::error::NewFolderHistoryIssue as Issue;
        let message = match failure.issue {
            Issue::Changed | Issue::Conflict | Issue::NotEmpty => Message::UndoNewLinkChanged,
            Issue::Unverified => Message::UndoNewLinkUnverified,
            Issue::Missing | Issue::ParentMissing => Message::UndoNewLinkMissing,
        };
        return (message, failure.path.clone());
    }

    if let CommandError::NewFolderHistory(failure) = error {
        use oxyde_core::models::error::NewFolderHistoryIssue as Issue;
        let message = match failure.issue {
            Issue::Changed | Issue::Conflict => Message::UndoNewFolderChanged,
            Issue::Unverified => Message::UndoNewFolderUnverified,
            Issue::NotEmpty => Message::UndoNewFolderNotEmpty,
            Issue::Missing | Issue::ParentMissing => Message::UndoNewFolderMissing,
        };
        return (message, failure.path.clone());
    }
    if let CommandError::HistoryIdentity(failure) = error {
        let message = match failure.issue {
            oxyde_core::models::error::HistoryIdentityIssue::Changed => {
                Message::UndoCopyIdentityChanged
            }
            oxyde_core::models::error::HistoryIdentityIssue::Unverified => {
                Message::UndoCopyUnverified
            }
        };
        (message, failure.path.clone())
    } else {
        (Message::UndoFailed, plain(error))
    }
}

pub fn redo_failure(error: &CommandError) -> (Message, String) {
    if let CommandError::HistoryRename(failure) = error {
        let message = match failure.issue {
            oxyde_core::models::error::HistoryIdentityIssue::Changed => Message::RedoRenameChanged,
            oxyde_core::models::error::HistoryIdentityIssue::Unverified => {
                Message::RedoRenameUnverified
            }
        };
        return (message, failure.path.clone());
    }
    if let CommandError::HistoryMove(failure) = error {
        use oxyde_core::models::error::HistoryMoveIssue as Issue;
        let message = match failure.issue {
            Issue::Changed => Message::RedoMoveChanged,
            Issue::Conflict => Message::RedoMoveConflict,
            Issue::Unverified => Message::RedoMoveUnverified,
            Issue::Incomplete => Message::RedoMoveIncomplete,
        };
        return (message, failure.detail.clone());
    }

    if let CommandError::LinkHistory(failure) = error {
        use oxyde_core::models::error::NewFolderHistoryIssue as Issue;
        let message = match failure.issue {
            Issue::Missing | Issue::ParentMissing => Message::RedoNewLinkParentMissing,
            // Changed and unverified come from taking back what a Redo had made.
            _ => Message::RedoNewLinkConflict,
        };
        return (message, failure.path.clone());
    }
    if let CommandError::NewFolderHistory(failure) = error {
        use oxyde_core::models::error::NewFolderHistoryIssue as Issue;
        let message = match failure.issue {
            Issue::Changed | Issue::Conflict => Message::RedoNewFolderConflict,
            Issue::Missing | Issue::ParentMissing => Message::RedoNewFolderParentMissing,
            Issue::Unverified | Issue::NotEmpty => Message::RedoNewFolderUnverified,
        };
        return (message, failure.path.clone());
    }
    if let CommandError::HistoryCopy(failure) = error {
        let message = match failure.issue {
            oxyde_core::models::error::HistoryCopyIssue::SourceChanged => {
                Message::RedoCopySourceChanged
            }
            // An Undo's, which tells its own.
            oxyde_core::models::error::HistoryCopyIssue::Unverified
            | oxyde_core::models::error::HistoryCopyIssue::OnlyCopy => Message::RedoCopyUnverified,
        };
        (message, failure.path.clone())
    } else {
        (Message::RedoFailed, plain(error))
    }
}

pub fn path_load_status(error: &CommandError) -> crate::workspace::TabLoadStatus {
    if let Some(failure) =
        oxyde_core::models::error::ArchiveListingFailure::from_message(&error.to_string())
    {
        return crate::workspace::TabLoadStatus::ArchiveListing(failure);
    }
    if let Some(failure) =
        oxyde_core::models::error::ArchiveLimitFailure::from_message(&error.to_string())
    {
        crate::workspace::TabLoadStatus::ArchiveLimit(failure)
    } else {
        crate::workspace::TabLoadStatus::Error(path_load_message(error))
    }
}

/// Maps backend failures to concise UI message keys.
/// Technical details remain available in logs instead of leaking OS error strings to users.
pub fn path_load_message(error: &CommandError) -> Message {
    match oxyde_core::models::error::ArchivePasswordFailure::from_message(&error.to_string()) {
        Some(oxyde_core::models::error::ArchivePasswordFailure::Required) => {
            return Message::ArchivePasswordRequired
        }
        Some(oxyde_core::models::error::ArchivePasswordFailure::Wrong) => {
            return Message::ArchivePasswordRejected
        }
        None => {}
    }
    if oxyde_core::models::error::ServerNoAnswer::from_message(&error.to_string()) {
        return Message::PathServerNoAnswer;
    }
    match error {
        CommandError::PathNotFound(_) => Message::PathNotFound,
        CommandError::AccessDenied(_) => Message::PathAccessDenied,
        CommandError::VolumeLocked(_) => Message::PathLocked,
        CommandError::ArchiveError(detail) => archive_load_message(detail),
        // The path is not at fault.
        _ if crate::format::system_error(&error.to_string())
            == Some(Message::SystemErrorNetwork) =>
        {
            Message::SystemErrorNetwork
        }
        _ => Message::PathLoadFailed,
    }
}

/// An archive that does not open: the system's refusal when there is one, else its content.
fn archive_load_message(detail: &str) -> Message {
    use oxyde_archive_protocol::utils::archive_listing_protocol::DIRECTORY_NOT_FOUND;
    if detail.contains(DIRECTORY_NOT_FOUND) {
        return Message::PathNotFound;
    }
    match crate::format::system_error(detail) {
        Some(Message::SystemErrorNotFound) => Message::PathNotFound,
        Some(message) => message,
        // Replaced while it was read, or refused for a reason without words of ours.
        None if detail.contains("(os error ")
            || oxyde_core::models::error::ArchiveSourceConflict::from_message(detail) =>
        {
            Message::PathLoadFailed
        }
        None => Message::PathArchiveUnreadable,
    }
}

/// Whether a folder already shown keeps its list when reading it again fails with `message`:
/// for a passing reason (network drop, busy volume), not when it is gone, refused or locked.
pub fn keeps_list(message: Message) -> bool {
    !matches!(
        message,
        Message::PathNotFound
            | Message::PathAccessDenied
            | Message::PathAccessDeniedByServer
            | Message::PathLocked
            | Message::ArchivePasswordRequired
            | Message::ArchivePasswordRejected
    )
}

/// The system's code of a refused listing: its text is in the system's language, the code
/// is not.
pub fn system_code(error: &CommandError) -> Option<i32> {
    // ERROR_ACCESS_DENIED, whose text is not kept.
    if cfg!(windows) && matches!(error, CommandError::AccessDenied(_)) {
        return Some(5);
    }
    let text = error.to_string();
    let (_, tail) = text.rsplit_once("(os error ")?;
    tail.split_once(')')?.0.parse().ok()
}

/// Whether the user's rights refused it, by the system's code: neither a read-only volume nor
/// an item in use.
pub fn rights_refused(error: &CommandError) -> bool {
    // ERROR_ACCESS_DENIED; EPERM and EACCES.
    let codes: &[i32] = if cfg!(windows) { &[5] } else { &[1, 13] };
    matches!(error, CommandError::AccessDenied(_))
        || system_code(error).is_some_and(|code| codes.contains(&code))
}

/// Store a message key, so an error is translated in the current UI language.
pub fn rename_message(error: &CommandError) -> Message {
    if oxyde_core::models::error::ArchiveSourceConflict::from_message(&error.to_string()) {
        return Message::ArchiveSourceChanged;
    }
    if error
        .to_string()
        .contains(oxyde_core::models::error::ARCHIVE_READ_ONLY)
    {
        return Message::ArchiveReadOnly;
    }
    match oxyde_core::models::error::ArchivePasswordFailure::from_message(&error.to_string()) {
        Some(oxyde_core::models::error::ArchivePasswordFailure::Required) => {
            return Message::ArchivePasswordRequired
        }
        Some(oxyde_core::models::error::ArchivePasswordFailure::Wrong) => {
            return Message::ArchivePasswordRejected
        }
        None => {}
    }
    if oxyde_core::models::error::CaseOnlyRenameIgnored::from_message(&error.to_string()) {
        return Message::RenameCaseOnly;
    }
    if rights_refused(error) {
        return Message::RenameAccessDenied;
    }
    // Neither is the name's fault.
    if let Some(cause @ (Message::SystemErrorReadOnly | Message::SystemErrorInUse)) =
        crate::format::system_error(&error.to_string())
    {
        return cause;
    }
    match error {
        CommandError::IoError(message) if already_exists(message) => Message::RenameAlreadyExists,
        CommandError::PathNotFound(_) => Message::RenameNotFound,
        CommandError::IoError(_) | CommandError::PathError(_) => Message::RenameInvalidName,
        _ => Message::RenameUnavailable,
    }
}

/// The system's text is in its language; its code is not. Oxyde's own errors say it in English.
fn already_exists(message: &str) -> bool {
    // ERROR_FILE_EXISTS and ERROR_ALREADY_EXISTS on Windows, EEXIST elsewhere.
    let codes: &[&str] = if cfg!(windows) {
        &["(os error 80)", "(os error 183)"]
    } else {
        &["(os error 17)"]
    };
    codes.iter().any(|code| message.contains(code))
        || message.to_ascii_lowercase().contains("already exists")
}

#[cfg(test)]
#[path = "errors/tests/system_code.rs"]
mod system_code_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_listing_given_up_on_its_server_says_so_in_every_language() {
        use crate::i18n::{I18n, Language};
        let error = CommandError::IoError(
            oxyde_core::models::error::ServerNoAnswer {
                path: "/run/user/1000/gvfs/x".into(),
            }
            .to_string(),
        );
        assert_eq!(path_load_message(&error), Message::PathServerNoAnswer);
        for language in Language::ALL {
            assert!(!I18n::for_language(language)
                .text(Message::PathServerNoAnswer)
                .contains("path-error"));
        }
    }
    #[test]
    fn undo_recovery_error_translates_locations_without_exposing_technical_details() {
        use crate::i18n::{I18n, Language};
        use oxyde_core::models::error::HistoryUndoRecoveryFailure;
        let locations = "C:\\Données_日本語\\{ $detail }\nD:\\Récupération\\output";
        let error = CommandError::from(std::io::Error::other(HistoryUndoRecoveryFailure {
            locations: locations.into(),
            technical_detail: "technical reason hidden from UI".into(),
        }));
        let (message, detail) = undo_failure(&error);
        assert_eq!(message, Message::UndoRecoveryIncomplete);
        assert_eq!(detail, locations);
        // The notice lists the locations below this heading.
        for language in Language::ALL {
            let rendered = I18n::for_language(language).text(message);
            assert!(!rendered.contains(message.key()));
        }
    }

    #[test]
    fn redo_move_errors_are_translated_and_keep_literal_paths_in_all_languages() {
        use crate::i18n::{I18n, Language};
        use fluent_bundle::FluentArgs;
        use oxyde_core::models::error::{HistoryMoveFailure, HistoryMoveIssue as Issue};
        let path = "C:\\Données_日本語\\{ $detail }";
        for (issue, expected) in [
            (Issue::Changed, Message::RedoMoveChanged),
            (Issue::Conflict, Message::RedoMoveConflict),
            (Issue::Unverified, Message::RedoMoveUnverified),
            (Issue::Incomplete, Message::RedoMoveIncomplete),
        ] {
            let error = CommandError::from(std::io::Error::other(HistoryMoveFailure {
                issue,
                detail: path.into(),
            }));
            let (message, detail) = redo_failure(&error);
            assert_eq!(message, expected);
            assert_eq!(detail, path);
            for language in Language::ALL {
                let mut args = FluentArgs::new();
                args.set("detail", detail.as_str());
                let rendered = I18n::for_language(language).text_with_args(message, &args);
                // The notice of an incomplete one lists its locations apart.
                let listed = issue == Issue::Incomplete;
                assert_eq!(rendered.contains(path), !listed, "{language:?}: {rendered}");
                assert!(!rendered.contains(message.key()));
                assert!(!rendered.contains("Move history"));
            }
        }
    }

    #[test]
    fn new_folder_history_messages_preserve_literal_paths_in_every_language() {
        use crate::i18n::{I18n, Language};
        use fluent_bundle::FluentArgs;
        use oxyde_core::models::error::{NewFolderHistoryFailure, NewFolderHistoryIssue as Issue};
        let path = "C:\\Données_日本語\\{ $detail }";
        for (redo, issue, message) in [
            (false, Issue::Changed, Message::UndoNewFolderChanged),
            (false, Issue::Unverified, Message::UndoNewFolderUnverified),
            (false, Issue::NotEmpty, Message::UndoNewFolderNotEmpty),
            (false, Issue::Missing, Message::UndoNewFolderMissing),
            (true, Issue::Conflict, Message::RedoNewFolderConflict),
            (
                true,
                Issue::ParentMissing,
                Message::RedoNewFolderParentMissing,
            ),
            (true, Issue::Unverified, Message::RedoNewFolderUnverified),
        ] {
            let error = CommandError::from(std::io::Error::other(NewFolderHistoryFailure {
                issue,
                path: path.into(),
            }));
            let (actual, detail) = if redo {
                redo_failure(&error)
            } else {
                undo_failure(&error)
            };
            assert_eq!(actual, message);
            assert_eq!(detail, path);
            for language in Language::ALL {
                let mut args = FluentArgs::new();
                args.set("detail", detail.as_str());
                let rendered = I18n::for_language(language).text_with_args(actual, &args);
                assert!(rendered.contains(path), "{language:?}: {rendered}");
                assert!(!rendered.contains(message.key()));
                assert!(!rendered.contains("New-folder history"));
            }
        }
    }

    #[test]
    fn undo_identity_failures_are_translated_and_preserve_literal_paths() {
        use crate::i18n::{I18n, Language};
        use fluent_bundle::FluentArgs;
        use oxyde_core::models::error::{HistoryIdentityFailure, HistoryIdentityIssue};
        for path in [
            "C:\\école\\{ $detail }.txt",
            "C:\\dossier_日本語\\{ $detail }",
        ] {
            for (issue, message) in [
                (
                    HistoryIdentityIssue::Changed,
                    Message::UndoCopyIdentityChanged,
                ),
                (
                    HistoryIdentityIssue::Unverified,
                    Message::UndoCopyUnverified,
                ),
            ] {
                let error = CommandError::from(std::io::Error::other(HistoryIdentityFailure {
                    issue,
                    path: path.into(),
                }));
                let (actual, detail) = undo_failure(&error);
                assert_eq!(actual, message);
                assert_eq!(detail, path);
                for language in Language::ALL {
                    let mut args = FluentArgs::new();
                    args.set("detail", detail.as_str());
                    let rendered = I18n::for_language(language).text_with_args(actual, &args);
                    assert!(rendered.contains(path), "{language:?}: {rendered}");
                    assert!(!rendered.contains("History file identity"));
                    assert!(!rendered.contains(actual.key()));
                }
            }
        }
        assert_eq!(
            undo_failure(&CommandError::Other("unrelated".into())).0,
            Message::UndoFailed
        );
    }
    #[test]
    fn rename_identity_failures_are_translated_for_undo_and_redo() {
        use crate::i18n::{I18n, Language};
        use fluent_bundle::FluentArgs;
        use oxyde_core::models::error::{HistoryIdentityIssue, HistoryRenameFailure};
        let path = "C:/école_日本語/{ $detail }";
        for (issue, undo, redo) in [
            (
                HistoryIdentityIssue::Changed,
                Message::UndoRenameChanged,
                Message::RedoRenameChanged,
            ),
            (
                HistoryIdentityIssue::Unverified,
                Message::UndoRenameUnverified,
                Message::RedoRenameUnverified,
            ),
        ] {
            let error = CommandError::from(std::io::Error::other(HistoryRenameFailure {
                issue,
                path: path.into(),
            }));
            assert_eq!(undo_failure(&error), (undo, path.into()));
            assert_eq!(redo_failure(&error), (redo, path.into()));
            for language in Language::ALL {
                for message in [undo, redo] {
                    let mut args = FluentArgs::new();
                    args.set("detail", path);
                    let rendered = I18n::for_language(language).text_with_args(message, &args);
                    assert!(rendered.contains(path), "{language:?}: {rendered}");
                    assert!(!rendered.contains(message.key()));
                    assert!(!rendered.contains("Rename history"));
                }
            }
        }
    }
    #[test]
    fn move_identity_failures_are_translated_for_undo_and_redo() {
        use crate::i18n::{I18n, Language};
        use fluent_bundle::FluentArgs;
        use oxyde_core::models::error::{HistoryMoveFailure, HistoryMoveIssue};
        let path = "C:\\école_日本語\\{ $detail }.txt";
        for (issue, undo, redo) in [
            (
                HistoryMoveIssue::Changed,
                Message::UndoMoveChanged,
                Message::RedoMoveChanged,
            ),
            (
                HistoryMoveIssue::Unverified,
                Message::UndoMoveUnverified,
                Message::RedoMoveUnverified,
            ),
        ] {
            let error = CommandError::HistoryMove(HistoryMoveFailure {
                issue,
                detail: path.into(),
            });
            assert_eq!(undo_failure(&error), (undo, path.into()));
            assert_eq!(redo_failure(&error), (redo, path.into()));
            for language in Language::ALL {
                for message in [undo, redo] {
                    let mut args = FluentArgs::new();
                    args.set("detail", path);
                    let rendered = I18n::for_language(language).text_with_args(message, &args);
                    assert!(rendered.contains(path), "{language:?}: {rendered}");
                    assert!(!rendered.contains(message.key()));
                    assert!(!rendered.contains("History move"));
                }
            }
        }
    }
    #[test]
    fn redo_copy_failures_explain_the_cause_with_a_literal_path() {
        use crate::i18n::I18n;
        use fluent_bundle::FluentArgs;
        use oxyde_config::models::preferences::Language;
        use oxyde_core::models::error::{HistoryCopyFailure, HistoryCopyIssue};
        let path = "C:\\école\\{ $detail }.txt";
        for (issue, expected) in [
            (
                HistoryCopyIssue::SourceChanged,
                Message::RedoCopySourceChanged,
            ),
            (HistoryCopyIssue::Unverified, Message::RedoCopyUnverified),
        ] {
            let error = CommandError::from(std::io::Error::other(HistoryCopyFailure {
                issue,
                path: path.into(),
            }));
            let (message, detail) = redo_failure(&error);
            assert_eq!(message, expected);
            assert_eq!(detail, path);
            for language in Language::ALL {
                let mut args = FluentArgs::new();
                args.set("detail", detail.as_str());
                let rendered = I18n::for_language(language).text_with_args(message, &args);
                assert!(rendered.contains(path), "{language:?}: {rendered}");
                assert!(!rendered.contains("Redo copy source changed"));
                assert!(!rendered.contains(message.key()));
            }
        }
        assert_eq!(
            redo_failure(&CommandError::Other("unrelated error".into())).0,
            Message::RedoFailed
        );
    }
    #[test]
    fn archive_rename_conflicts_explain_that_the_current_archive_was_preserved() {
        assert_eq!(
            rename_message(&CommandError::IoError(
                oxyde_core::models::error::ArchiveSourceConflict.to_string()
            )),
            Message::ArchiveSourceChanged
        );
    }

    #[test]
    fn archive_listing_limits_retain_the_threshold_in_the_tab() {
        use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
        let failure = ArchiveLimitFailure {
            kind: ArchiveLimitKind::Entries,
            limit: 100_000,
        };
        let error = CommandError::ArchiveError(format!("Decoder failed: {failure}"));
        assert!(
            matches!(path_load_status(&error), crate::workspace::TabLoadStatus::ArchiveLimit(actual) if actual == failure)
        );
        assert!(matches!(
            path_load_status(&CommandError::AccessDenied("private".into())),
            crate::workspace::TabLoadStatus::Error(Message::PathAccessDenied)
        ));
    }

    #[test]
    fn path_errors_map_to_translation_keys_without_operating_system_details() {
        assert_eq!(
            path_load_message(&CommandError::PathNotFound("E:\\missing".into())),
            Message::PathNotFound
        );
        assert_eq!(
            path_load_message(&CommandError::AccessDenied("C:\\private".into())),
            Message::PathAccessDenied
        );
        assert_eq!(
            path_load_message(&CommandError::VolumeLocked("E:\\".into())),
            Message::PathLocked
        );
        assert_eq!(
            path_load_message(&CommandError::IoError("os error 3".into())),
            Message::PathLoadFailed
        );
    }

    #[test]
    fn a_damaged_archive_is_not_told_as_a_wrong_path() {
        let archive = |detail: &str| path_load_message(&CommandError::ArchiveError(detail.into()));
        assert_eq!(
            archive("invalid Zip archive: Could not find EOCD"),
            Message::PathArchiveUnreadable
        );
        assert_eq!(
            archive("Archive directory not found"),
            Message::PathNotFound
        );
        assert_eq!(archive("gone (os error 2)"), Message::PathNotFound);
        assert_eq!(archive("other (os error 9999)"), Message::PathLoadFailed);
        let in_use = if cfg!(windows) { 32 } else { 26 };
        assert_eq!(
            archive(&format!("held (os error {in_use})")),
            Message::SystemErrorInUse
        );
        assert_eq!(
            archive(&oxyde_core::models::error::ArchiveSourceConflict.to_string()),
            Message::PathLoadFailed
        );
    }

    #[test]
    fn a_network_out_of_reach_is_told_and_keeps_the_list_shown() {
        let code = if cfg!(windows) { 53 } else { 112 };
        let message =
            path_load_message(&CommandError::IoError(format!("no path (os error {code})")));
        assert_eq!(message, Message::SystemErrorNetwork);
        assert!(keeps_list(message));
        assert!(keeps_list(Message::PathLoadFailed));
        assert!(keeps_list(Message::PathServerNoAnswer));
        assert!(keeps_list(Message::PathArchiveUnreadable));
        assert!(!keeps_list(Message::PathNotFound));
        assert!(!keeps_list(Message::PathAccessDenied));
        assert!(!keeps_list(Message::PathLocked));
    }

    #[test]
    fn rename_conflicts_are_localized_without_os_error_details() {
        assert_eq!(
            rename_message(&CommandError::IoError(
                "Rename target already exists: D:\\Tests\\2".to_string()
            )),
            Message::RenameAlreadyExists
        );
        // A localized system text still carries its code.
        let code = if cfg!(windows) { 183 } else { 17 };
        assert_eq!(
            rename_message(&CommandError::IoError(format!(
                "Impossible de créer un fichier déjà existant. (os error {code})"
            ))),
            Message::RenameAlreadyExists
        );
    }
}
