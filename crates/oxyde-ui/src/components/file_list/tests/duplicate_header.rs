use super::*;
use oxyde_config::models::preferences::Language;
use oxyde_platform_api::models::DuplicateMember;

fn file(size: u64, content: DuplicateContent) -> FileEntry {
    FileEntry {
        name: "photo.jpg".into(),
        size,
        duplicate: Some(DuplicateMember {
            content,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Without the marks isolating the direction of a number.
fn plain(text: SharedString) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

#[::core::prelude::v1::test]
fn a_header_counts_the_copies_and_gives_their_size() {
    let i18n = I18n::for_language(Language::English);
    let files = [2048, 2048, 4096].map(|size| file(size, DuplicateContent::NotCompared));
    let same = Summary::of(&files, &[0, 1], &i18n).unwrap();
    assert_eq!(same.name, "photo.jpg");
    assert_eq!(plain(same.count_text(&i18n)), "2 copies");
    assert_eq!(same.size, format_size(2048, false, true, i18n.language()));
    // By name alone, copies may differ in size.
    let other = Summary::of(&files, &[0, 2], &i18n).unwrap();
    assert!(other.size.contains(&same.size) && other.size.len() > same.size.len());
    assert!(Summary::of(&files, &[], &i18n).is_none());
}

#[::core::prelude::v1::test]
fn files_unlike_all_others_are_not_called_copies() {
    let i18n = I18n::for_language(Language::English);
    let files = [file(10, DuplicateContent::Different)];
    let summary = Summary::of(&files, &[0], &i18n).unwrap();
    assert_eq!(summary.content, DuplicateContent::Different);
    assert_eq!(plain(summary.count_text(&i18n)), "1 file");
}
