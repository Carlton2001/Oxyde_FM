use super::*;
use crate::app::duplicate_tab::test_group;
use crate::i18n::Language;

#[::core::prelude::v1::test]
fn the_strip_tells_copies_from_names_and_from_other_files() {
    let i18n = I18n::for_language(Language::English);
    // Without the marks Fluent puts around values.
    let text =
        |group: &Group, one| summary(group, one, &i18n).replace(['\u{2068}', '\u{2069}'], "");
    let same = test_group(&[1024, 1024, 1024], DuplicateContent::NotCompared);
    assert_eq!(text(&same, false), "3 copies of 1.0 KB");
    assert_eq!(text(&same, true), "3 names for a single file of 1.0 KB");
    let named = test_group(&[1024, 2048], DuplicateContent::NotCompared);
    assert_eq!(text(&named, false), "2 files, 1.0 KB – 2.0 KB");
    let different = test_group(&[1024, 1024], DuplicateContent::Different);
    assert_eq!(text(&different, false), "2 files, 1.0 KB");
}
