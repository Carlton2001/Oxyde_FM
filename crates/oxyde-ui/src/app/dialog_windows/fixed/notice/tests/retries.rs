use super::{notice, RetriedWork};
use crate::i18n::{I18n, Language, Message};
use oxyde_core::models::error::{FilesNotGiven, DEVICE_CONVERSION, PORTABLE_DEVICE_GONE};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};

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
        names,
        first,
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
        assert_eq!(
            shown("busy", Some(&deletion()), &i18n),
            (
                text(Message::DeleteFailedTitle),
                hint(Message::DeleteRetryHint)
            )
        );
        for message in [
            Message::FilesNotGivenHint,
            Message::FilesNotGivenOriginalsHint,
        ] {
            let label = text(Message::Retry);
            assert!(text(message).contains(label.as_ref()), "{message:?}");
        }
    }
}
