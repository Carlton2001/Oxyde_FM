use super::*;
use crate::i18n::Language;

#[::core::prelude::v1::test]
fn the_warning_tells_each_reason_a_file_was_not_compared() {
    let i18n = I18n::for_language(Language::English);
    let unread = left_out(Message::DuplicateUnreadable, 1, &i18n);
    let online = left_out(Message::DuplicateOnlineOnly, 2, &i18n);
    assert!(warning(0, 0, &i18n).is_none());
    assert_eq!(warning(1, 0, &i18n).unwrap().0, unread);
    assert_eq!(warning(0, 2, &i18n).unwrap().0, online);
    let (text, tooltip) = warning(1, 2, &i18n).unwrap();
    assert_eq!(text, format!("{unread} {online}"));
    assert_eq!(tooltip, format!("{unread}\n{online}"));
}

#[::core::prelude::v1::test]
fn the_bar_names_the_folders_searched_and_its_tooltip_adds_their_paths() {
    let i18n = I18n::for_language(Language::English);
    let root = |names: &[&str]| {
        let path: std::path::PathBuf = names.iter().collect();
        format!("{}{}", std::path::MAIN_SEPARATOR, path.display())
    };
    let roots = [root(&["data", "Photos"]), root(&["data", "Music"])];
    // Without the marks Fluent puts around values.
    let plain = |text: &str| text.replace(['\u{2068}', '\u{2069}'], "");
    let whole = format!("Duplicates in Photos, Music\n{}", roots.join("\n"));
    let (text, tooltip) = searched(&roots, true, &i18n);
    assert_eq!(plain(&text), "Duplicates in Photos, Music");
    assert_eq!(plain(&tooltip), whole);
    let (names, tooltip) = searched(&roots, false, &i18n);
    assert_eq!(names, "Photos, Music");
    assert_eq!(plain(&tooltip), whole);
}
