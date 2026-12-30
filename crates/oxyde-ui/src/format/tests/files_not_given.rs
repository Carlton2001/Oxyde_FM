use super::{error_detail, files_not_given, Language};
use crate::i18n::{I18n, Message};
use oxyde_core::models::error::{
    ArchiveHoldsLinks, ArchiveLinkIssue, FilesNotGiven, MemberLeft, DEVICE_CONVERSION,
};

fn left(failed: usize, first: String) -> FilesNotGiven {
    FilesNotGiven {
        failed,
        total: 1436,
        skipped: false,
        names: vec!["202611__/IMG_2.MOV".into()],
        first,
        archived: Vec::new(),
    }
}

#[test]
fn files_a_device_did_not_give_are_counted_with_their_cause_in_every_language() {
    let conversion = format!("Cannot copy \"/a\" to \"/b\": I/O ({DEVICE_CONVERSION})");
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for failed in [1, 12] {
            let (heading, cause) = files_not_given(&left(failed, conversion.clone()), &i18n);
            assert!(heading.contains(&failed.to_string()), "{heading}");
            assert!(heading.contains("436") && !heading.contains("{$"));
            // The files are listed: only the advice is left to give.
            assert_eq!(cause, i18n.text(Message::DeviceConversionAdvice).as_ref());
        }
        let other = left(2, "Cannot copy \"/a\" to \"/b\": odd".into());
        let shown = error_detail(&other.to_string(), &i18n);
        assert!(shown.contains("odd"), "{shown}");
        assert!(!shown.contains("Files not given"), "{shown}");
        // No longer on the phone when it was asked for again.
        let missing = std::io::Error::from_raw_os_error(2);
        let missing = left(1, format!("Cannot find \"/a\": {missing}"));
        let cause = files_not_given(&missing, &i18n).1;
        assert!(cause.starts_with(i18n.text(Message::SystemErrorNotFound).as_ref()));
    }
}

#[test]
fn what_the_user_skipped_is_not_blamed_on_a_device() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for failed in [1, 12] {
            let mut skipped = left(failed, "error_access_denied".into());
            let given = files_not_given(&skipped, &i18n).0;
            skipped.skipped = true;
            let (heading, cause) = files_not_given(&skipped, &i18n);
            assert!(heading.contains(&failed.to_string()), "{heading}");
            assert!(heading != given && !heading.contains("{$"));
            let denied = i18n.text(Message::SystemErrorAccessDenied);
            assert_eq!(cause, denied.as_ref());
        }
    }
}

/// A name may repeat what the messages of other failures start with.
#[test]
fn the_names_of_the_files_are_not_read_as_a_failure() {
    let mut named = left(1, "odd".into());
    named.names = vec!["Items not deleted: {}\n.jpg".into()];
    let i18n = I18n::for_language(Language::English);
    let shown = error_detail(&named.to_string(), &i18n);
    let heading = files_not_given(&named, &i18n).0;
    assert!(shown.starts_with(heading.as_ref()), "{shown}");
    assert_eq!(FilesNotGiven::from_message(&named.to_string()), Some(named));
}

#[test]
fn links_left_out_of_an_archive_are_counted_by_cause_in_every_language() {
    let causes = [
        (MemberLeft::Outside, Message::ArchiveLeftOutside),
        (MemberLeft::Unreadable, Message::ArchiveLeftUnreadable),
        (MemberLeft::NoOriginal, Message::ArchiveLeftNoOriginal),
        (MemberLeft::NameTaken, Message::ArchiveLeftNameTaken),
        (MemberLeft::RightMissing, Message::ArchiveLeftRightMissing),
        (MemberLeft::Protected, Message::ArchiveLeftProtected),
        (MemberLeft::Damaged, Message::ArchiveLeftDamaged),
        (MemberLeft::NotHeld, Message::ArchiveLeftNotHeld),
        (MemberLeft::TooLong, Message::ArchiveLeftTooLong),
        (MemberLeft::Special, Message::ArchiveLeftSpecial),
        (MemberLeft::NoReturn, Message::ArchiveLeftNoReturn),
    ];
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for count in [1, 7] {
            let mut left = left(causes.len() * count, String::new());
            left.archived = causes.iter().map(|(cause, _)| (*cause, count)).collect();
            let (heading, cause) = files_not_given(&left, &i18n);
            assert!(
                heading.contains(&(causes.len() * count).to_string()),
                "{heading}"
            );
            let lines: Vec<_> = cause.lines().collect();
            assert_eq!(lines.len(), causes.len());
            for line in lines {
                assert!(line.contains(&count.to_string()), "{line}");
                assert!(!line.contains("{$") && !line.contains("archive-left"));
            }
            // With what the user skipped meanwhile, and why.
            left.failed += 2;
            left.skipped = true;
            left.first = "error_access_denied".into();
            let cause = files_not_given(&left, &i18n).1;
            let denied = i18n.text(Message::SystemErrorAccessDenied);
            assert!(cause.ends_with(denied.as_ref()), "{cause}");
            assert_eq!(cause.lines().count(), causes.len() + 2);
        }
        let held = ArchiveHoldsLinks {
            path: "docs/link".into(),
        };
        let shown = error_detail(&format!("Archive Error: {held}"), &i18n);
        assert!(shown.contains("docs/link") && !shown.contains("it would lose:"));
        for issue in [
            ArchiveLinkIssue::Broken,
            ArchiveLinkIssue::Folder,
            ArchiveLinkIssue::Special,
        ] {
            let shown = error_detail(&format!("Archive Error: {issue}"), &i18n);
            assert!(!shown.contains("Archive Error"), "{shown}");
        }
    }
}
