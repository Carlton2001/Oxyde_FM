use super::{error_detail, files_not_given, Language};
use crate::i18n::{I18n, Message};
use oxyde_core::models::error::{FilesNotGiven, DEVICE_CONVERSION};

fn left(failed: usize, first: String) -> FilesNotGiven {
    FilesNotGiven {
        failed,
        total: 1436,
        names: vec!["202611__/IMG_2.MOV".into()],
        first,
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

/// A name may repeat what the messages of other failures start with.
#[test]
fn the_names_of_the_files_are_not_read_as_a_failure() {
    let mut named = left(1, "odd".into());
    named.names = vec!["Delete batch [1/2]: \"a\"\n.jpg".into()];
    let i18n = I18n::for_language(Language::English);
    let shown = error_detail(&named.to_string(), &i18n);
    let heading = files_not_given(&named, &i18n).0;
    assert!(shown.starts_with(heading.as_ref()), "{shown}");
    assert_eq!(FilesNotGiven::from_message(&named.to_string()), Some(named));
}
