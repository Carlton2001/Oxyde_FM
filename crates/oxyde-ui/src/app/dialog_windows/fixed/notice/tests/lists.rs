use super::notice;
use crate::app::trash_settings::Unrestored;
use crate::i18n::{I18n, Language, Message};

#[test]
fn what_an_undo_left_lists_its_paths_and_what_to_do() {
    let detail = "/home/a/{ $detail }\n/home/b";
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for key in [
            Message::UndoRecoveryIncomplete,
            Message::RedoMoveIncomplete,
            Message::UndoStagedOutputRetained,
            Message::UndoLeftInTrash,
            Message::RestoreRightsLeft,
        ] {
            let shown = notice(key, detail, None, &i18n);
            let paths: Vec<_> = shown.locations.iter().map(|(path, _)| &path[..]).collect();
            assert_eq!(paths, ["/home/a/{ $detail }", "/home/b"]);
            assert!(shown.hint.is_some() && shown.cause.is_none());
            // The paths are in the list alone.
            assert!(!shown.heading.contains("detail"), "{}", shown.heading);
        }
    }
}

fn unrestored(restored: usize, stopped: bool, items: &[(&str, &str)]) -> super::Notice {
    let items = items
        .iter()
        .map(|(path, why)| (path.to_string(), why.to_string()));
    let (key, detail) = Unrestored::new(restored, stopped, items).notice();
    notice(key, &detail, None, &I18n::for_language(Language::English))
}

#[test]
fn a_restoration_tells_why_each_item_stays() {
    let same = unrestored(2, false, &[("/a", "busy"), ("/b", "busy")]);
    assert_eq!(same.cause.as_deref(), Some("busy"));
    assert_eq!(same.locations, [("/a".into(), None), ("/b".into(), None)]);
    let heading = same.heading.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(heading, "2 items restored, 2 failed.");
    let each = unrestored(0, false, &[("/a", "busy"), ("/b", "gone")]);
    assert_eq!(each.cause, None);
    let why: Vec<_> = each
        .locations
        .iter()
        .map(|(_, why)| why.as_deref())
        .collect();
    assert_eq!(why, [Some("busy"), Some("gone")]);
    // The reason it stopped is that of all the others.
    let stopped = unrestored(1, true, &[("/a", "lost"), ("/b", "refused")]);
    assert_eq!(stopped.cause.as_deref(), Some("lost"));
}

#[test]
fn many_items_left_in_the_trash_are_counted() {
    let items: Vec<_> = (0..500)
        .map(|item| (item.to_string(), "busy".into()))
        .collect();
    let (key, detail) = Unrestored::new(0, false, items.into_iter()).notice();
    let shown = notice(key, &detail, None, &I18n::for_language(Language::English));
    assert_eq!(shown.locations.len(), 200);
    assert!(shown.more.unwrap().contains("300"));
}
