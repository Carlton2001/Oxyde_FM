use super::{kept, typed};
use crate::ui::i18n::Language;

#[test]
fn each_language_types_the_same_kept_pattern() {
    let pattern = "%Y.%m.%d %Hh%M";
    for (language, shown) in [
        (Language::French, "AAAA.MM.JJ hhhmm"),
        (Language::English, "YYYY.MM.DD hhhmm"),
        (Language::German, "JJJJ.MM.TT hhhmm"),
        (Language::Spanish, "AAAA.MM.DD hhhmm"),
        (Language::Italian, "AAAA.MM.GG hhhmm"),
    ] {
        assert_eq!(typed(pattern, language), shown);
        assert_eq!(kept(shown, language), pattern);
    }
}

#[test]
fn short_years_seconds_and_percent_signs_come_back_as_typed() {
    for shown in ["AA-MM-JJ_hh-mm-ss", "100% JJ", "A J M", "%", "été AAAA"] {
        assert_eq!(
            typed(&kept(shown, Language::French), Language::French),
            shown
        );
    }
    assert_eq!(kept("100%", Language::French), "100%%");
}

#[test]
fn codes_a_language_does_not_know_stay_as_they_are() {
    assert_eq!(typed("%q %Y %", Language::English), "%q YYYY %");
}
