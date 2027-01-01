use super::{notice, RetriedWork};
use crate::i18n::{I18n, Language, Message};
use oxyde_core::models::error::{
    DeleteBatchFailure, FilesNotGiven, NotEnoughSpace, DEVICE_CONVERSION, PORTABLE_DEVICE_GONE,
};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};
use std::path::Path;

fn transfer() -> RetriedWork {
    let operation = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    RetriedWork::Transfer(Box::new(operation))
}

fn deletion() -> RetriedWork {
    RetriedWork::Deletion {
        paths: vec!["/a".into()],
        permanent: false,
    }
}

fn left(first: String) -> String {
    let names = vec!["202611__/IMG_2.MOV".into()];
    let left = FilesNotGiven {
        failed: 1,
        total: 9,
        skipped: false,
        names,
        first,
        archived: Vec::new(),
        unverified: false,
    };
    left.to_string()
}

#[test]
fn a_transfer_offered_again_is_never_worded_as_a_deletion() {
    let shown = |detail: &str, work: Option<&RetriedWork>, i18n: &I18n| {
        let notice = notice(Message::TransferFailed, detail, work, i18n);
        (notice.title, notice.hint)
    };
    let conversion = left(format!("Cannot copy \"/a\": I/O ({DEVICE_CONVERSION})"));
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let text = |message| i18n.text(message);
        let hint = |message| Some(text(message));
        let odd = left("odd".into());
        assert_eq!(
            shown(&odd, Some(&transfer()), &i18n),
            (
                text(Message::FilesNotGivenTitle),
                hint(Message::FilesNotGivenHint)
            )
        );
        assert_eq!(shown(&odd, None, &i18n).1, None);
        let originals = hint(Message::FilesNotGivenOriginalsHint);
        assert_eq!(shown(&conversion, Some(&transfer()), &i18n).1, originals);
        // Its phone was not plugged in again yet.
        assert_eq!(
            shown(PORTABLE_DEVICE_GONE, Some(&transfer()), &i18n),
            (
                text(Message::TransferFailedTitle),
                hint(Message::FilesNotGivenHint)
            )
        );
        assert_eq!(shown(PORTABLE_DEVICE_GONE, None, &i18n).1, None);
        let full = NotEnoughSpace::new(Path::new("/a"), 2, 1).to_string();
        assert_eq!(
            shown(&full, Some(&transfer()), &i18n).1,
            hint(Message::SpaceHint)
        );
        assert_eq!(
            shown("busy", Some(&deletion()), &i18n),
            (
                text(Message::DeleteFailedTitle),
                hint(Message::DeleteRetryHint)
            )
        );
        let denied = oxyde_core::models::error::DeleteAccessDenied { path: "/a".into() };
        let closing = cfg!(target_os = "windows").then(|| text(Message::DeleteRetryHint));
        assert_eq!(
            shown(&denied.to_string(), Some(&deletion()), &i18n).1,
            closing
        );
        for message in [
            Message::FilesNotGivenHint,
            Message::FilesNotGivenOriginalsHint,
            Message::SpaceHint,
        ] {
            let label = text(Message::Retry);
            assert!(text(message).contains(label.as_ref()), "{message:?}");
        }
    }
}

#[test]
fn what_was_skipped_or_kept_is_listed_with_how_to_take_it_again() {
    let mut skipped = FilesNotGiven::from_message(&left("odd".into())).unwrap();
    skipped.skipped = true;
    skipped.failed = 3;
    let kept = DeleteBatchFailure {
        failed: 3,
        total: None,
        unfinished: false,
        names: vec!["folder/locked".into()],
        first: "busy".into(),
    };
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let text = |message| i18n.text(message);
        let shown = |detail: &str, work: Option<&RetriedWork>| {
            notice(Message::TransferFailed, detail, work, &i18n)
        };
        let notice = shown(&skipped.to_string(), Some(&transfer()));
        assert_eq!(notice.locations, [("202611__/IMG_2.MOV".into(), None)]);
        assert!(notice.locations_label == Message::ItemsSkippedList);
        assert_eq!(notice.hint, Some(text(Message::ItemsSkippedHint)));
        assert!(notice.more.is_some_and(|more| more.contains('2')));
        // All of them were copied: only their sources stay.
        assert_eq!(shown(&skipped.to_string(), None).hint, None);
        let notice = shown(&kept.to_string(), Some(&deletion()));
        assert_eq!(notice.title, text(Message::DeleteFailedTitle));
        assert_eq!(notice.locations, [("folder/locked".into(), None)]);
        assert_eq!(notice.note, Some(text(Message::DeleteBatchProcessed)));
        assert!(notice.heading.contains('3') && !notice.heading.contains("{$"));
        // The volume left: more than what was counted stays.
        let mut cut = kept.clone();
        cut.unfinished = true;
        assert_eq!(shown(&cut.to_string(), Some(&deletion())).note, None);
        let label = text(Message::Retry);
        assert!(text(Message::ItemsSkippedHint).contains(label.as_ref()));
    }
}
