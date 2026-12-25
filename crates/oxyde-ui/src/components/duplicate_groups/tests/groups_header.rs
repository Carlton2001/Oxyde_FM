use super::*;
use crate::i18n::Language;

#[::core::prelude::v1::test]
fn the_total_shows_only_while_groups_are_hidden() {
    let i18n = I18n::for_language(Language::English);
    // Without the marks Fluent puts around values.
    let text = |shown, total, files| {
        counts(shown, total, files, &i18n)
            .map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
            .join(", ")
    };
    assert_eq!(
        text(2009, 2009, 9384),
        "2,009 duplicate groups, 9,384 files"
    );
    assert_eq!(
        text(131, 2009, 566),
        "131 of 2,009 duplicate groups, 566 files"
    );
}
