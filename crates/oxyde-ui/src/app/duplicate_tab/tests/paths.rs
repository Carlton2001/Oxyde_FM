use super::*;
use crate::app::advanced_search::parse_advanced_path;
use crate::app::search::{parse_search_path, search_label, search_path};

#[test]
fn a_location_gives_back_its_roots_and_options() {
    let roots = vec![r"C:\Users\Été ?".to_owned(), r"\\server\share".to_owned()];
    let options = DuplicateSearchOptions {
        by_name: true,
        by_content: true,
        skip_managed_folders: true,
        skip_hard_links: true,
        ..Default::default()
    };
    let path = duplicates_path(&roots, options);
    assert!(is_duplicates_path(&path));
    assert_eq!(parse_duplicates_path(&path), Some((roots, options)));
    // No other search takes it for its own.
    assert_eq!(parse_search_path(&path), None);
    assert!(parse_advanced_path(&path).is_none());
}

#[test]
fn other_searches_are_no_duplicates() {
    for path in [
        search_path("duplicates", "[query"),
        search_path(r"C:\duplicates", "duplicates"),
        "search://broken".into(),
        "C:/duplicates".into(),
        "trash://".into(),
    ] {
        assert!(!is_duplicates_path(&path), "{path}");
        assert_eq!(parse_duplicates_path(&path), None, "{path}");
    }
}

#[test]
fn the_tab_is_named_alike_whatever_was_searched() {
    let i18n = crate::i18n::I18n::for_language(oxyde_config::models::preferences::Language::French);
    let path = duplicates_path(&["C:/".into()], Default::default());
    assert_eq!(search_label(&path, &i18n).as_deref(), Some("Doublons"));
}
