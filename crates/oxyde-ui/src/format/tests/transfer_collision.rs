use super::*;

#[test]
fn a_name_taken_since_the_answers_is_explained_in_every_language() {
    use crate::i18n::{I18n, Message};
    use oxyde_core::models::error::DESTINATION_CHANGED;
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let translated = error_detail(DESTINATION_CHANGED, &i18n);
        assert_eq!(translated, i18n.text(Message::TransferDestinationChanged));
        assert!(!translated.contains(DESTINATION_CHANGED) && !translated.starts_with('['));
    }
}

#[test]
fn refused_replacement_of_a_link_is_translated_in_every_language() {
    use crate::i18n::{I18n, Message};
    let detail = format!(
        "Cannot copy \"/a\" to \"/b\": {}",
        oxyde_core::models::error::COPY_TARGET_NOT_REPLACEABLE
    );
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let translated = error_detail(&detail, &i18n);
        assert_eq!(
            translated,
            i18n.text(Message::TransferTargetNotReplaceable).to_string()
        );
        assert!(!translated.contains("Copy target"));
    }
}

#[test]
fn what_keeps_the_original_of_a_moved_file_is_explained_in_every_language() {
    use crate::i18n::{I18n, Message};
    use oxyde_core::models::error::{MOVED_COPY_GONE, MOVED_SOURCE_CHANGED};
    for (cause, message) in [
        (MOVED_COPY_GONE, Message::TransferMovedCopyGone),
        (MOVED_SOURCE_CHANGED, Message::TransferMovedSourceChanged),
    ] {
        for language in Language::ALL {
            let i18n = I18n::for_language(language);
            let translated = error_detail(&format!("{cause}: \"/b/photo\""), &i18n);
            assert_eq!(translated, i18n.text(message));
            assert!(!translated.starts_with('['));
        }
    }
}

#[test]
fn a_copy_that_differs_from_its_source_is_explained_in_every_language() {
    use crate::i18n::I18n;
    let detail = format!(
        "Cannot copy \"/a/photo\" to \"/b/photo\": {}",
        oxyde_core::models::error::COPY_DIFFERS_FROM_SOURCE
    );
    for language in Language::ALL {
        let translated = error_detail(&detail, &I18n::for_language(language));
        assert!(translated.contains("/a/photo"), "{translated}");
        assert!(translated.contains("/b/photo"), "{translated}");
        assert!(!translated.contains("differs from its source"));
        assert!(!translated.starts_with('['));
    }
}

#[test]
fn what_a_phone_refuses_is_explained_in_every_language() {
    use crate::i18n::I18n;
    use oxyde_core::models::error::*;
    let link = format!("{PORTABLE_HOLDS_NO_LINK}: \"/a/link\"");
    let gone = format!("Cannot copy \"/a\" to \"/b\": {PORTABLE_DEVICE_GONE}");
    let unconverted = format!(
        "Cannot copy \"/a/IMG_1.MOV\" to \"/b/IMG_1.MOV\": Input/output error (os error 5) ({DEVICE_CONVERSION})"
    );
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let advised = error_detail(&unconverted, &i18n);
        assert!(advised.contains("/a/IMG_1.MOV"), "{advised}");
        assert!(advised.contains("iPhone"), "{advised}");
        assert!(!advised.contains("/b/") && !advised.contains("os error"));
        assert!(error_detail(&link, &i18n).contains("/a/link"));
        for detail in [&link, &gone, PORTABLE_ARCHIVE_TRANSFER] {
            let translated = error_detail(detail, &i18n);
            assert!(!translated.contains("portable device"), "{translated}");
            assert!(!translated.starts_with('['), "{translated}");
        }
    }
}

#[test]
fn a_stale_trash_selection_is_translated_in_every_language() {
    use crate::i18n::{FluentArgs, I18n, Message};
    let detail = oxyde_core::models::error::CommandError::TrashError(
        oxyde_core::models::error::TrashSelectionUnavailable { count: 3 }.to_string(),
    )
    .to_string();
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let mut args = FluentArgs::new();
        args.set("count", 3);
        assert_eq!(
            error_detail(&detail, &i18n),
            i18n.text_with_args(Message::TrashSelectionUnavailable, &args)
                .to_string()
        );
        assert!(!error_detail(&detail, &i18n).contains("were not purged"));
    }
}

#[test]
fn a_deletion_refused_at_a_mount_is_translated_with_its_path() {
    use crate::i18n::{FluentArgs, I18n, Message};
    let path = "/home/user/b/lien";
    let failure = oxyde_core::models::error::MountNotEntered { path: path.into() };
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let translated = error_detail(&failure.to_string(), &i18n);
        let mut args = FluentArgs::new();
        args.set("path", path);
        assert_eq!(
            translated,
            i18n.text_with_args(Message::DeleteMountNotEntered, &args)
        );
        assert!(!translated.contains("Mount not entered"));
    }
}

#[cfg(target_os = "windows")]
#[test]
fn common_system_errors_are_translated_with_their_item() {
    use crate::i18n::{I18n, Message};
    let detail = format!(
        "Cannot copy {:?} to {:?}: Accès refusé. (os error 5)",
        std::path::Path::new(r"\\?\C:\Users\a.txt"),
        std::path::Path::new(r"\\?\D:\a.txt")
    );
    let detail = detail.as_str();
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let translated = error_detail(detail, &i18n);
        assert!(translated.starts_with(&*i18n.text(Message::SystemErrorAccessDenied)));
        assert!(translated.contains(r"C:\Users\a.txt → D:\a.txt"));
        assert!(!translated.contains("os error"));
    }
    let unknown = "Something odd (os error 4390)";
    assert_eq!(
        error_detail(unknown, &I18n::for_language(Language::ALL[0])),
        display_paths(unknown)
    );
}

#[test]
fn an_item_listed_but_unreachable_is_translated_with_its_path() {
    let detail = format!(
        "Failed to delete {:?}: {}",
        std::path::Path::new("/mnt/wsl/link"),
        oxyde_core::models::error::ITEM_LISTED_BUT_UNREACHABLE
    );
    for language in Language::ALL {
        let translated = error_detail(&detail, &crate::i18n::I18n::for_language(language));
        assert!(translated.contains("/mnt/wsl/link"));
        assert!(!translated.contains(oxyde_core::models::error::ITEM_LISTED_BUT_UNREACHABLE));
    }
}

#[test]
fn shell_trailing_dot_refusal_is_translated_with_its_path() {
    use crate::i18n::{FluentArgs, I18n, Message};
    let path = r"E:\notes.";
    let raw = oxyde_core::models::CommandError::PathError(format!(
        "{}: {path}",
        oxyde_core::models::error::SHELL_NAME_UNADDRESSABLE
    ))
    .to_string();
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let mut args = FluentArgs::new();
        args.set("path", path);
        assert_eq!(
            error_detail(&raw, &i18n),
            i18n.text_with_args(Message::ShellNameUnaddressable, &args)
                .to_string()
        );
    }
}

#[test]
fn what_keeps_the_clipboard_from_being_pasted_is_explained_in_every_language() {
    use crate::i18n::{I18n, Message};
    use oxyde_core::models::error::{CLIPBOARD_BUSY, PASTE_UNREADABLE_FOR_PHONE};
    for (raw, message) in [
        (CLIPBOARD_BUSY, Message::ClipboardBusy),
        (PASTE_UNREADABLE_FOR_PHONE, Message::PasteUnreadableForPhone),
    ] {
        let raw = oxyde_core::models::CommandError::SystemError(raw.into()).to_string();
        for language in Language::ALL {
            let i18n = I18n::for_language(language);
            assert_eq!(error_detail(&raw, &i18n), i18n.text(message).to_string());
        }
    }
}
