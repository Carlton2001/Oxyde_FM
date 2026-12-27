use super::*;
use crate::i18n::I18n;

#[test]
fn the_contents_of_a_folder_agree_in_number_and_group_their_digits() {
    let text = |language, files, folders| {
        format_counts(files, folders, &I18n::for_language(language))
            .replace(['\u{202f}', '\u{a0}'], " ")
            // The isolates Fluent puts around each value.
            .replace(['\u{2068}', '\u{2069}'], "")
    };
    assert_eq!(text(Language::English, 1, 0), "1 file, 0 folders");
    assert_eq!(text(Language::French, 1, 2), "1 fichier, 2 dossiers");
    assert_eq!(
        text(Language::French, 599_474, 125_251),
        "599 474 fichiers, 125 251 dossiers"
    );
    for language in Language::ALL {
        let text = text(language, 3, 4);
        assert!(
            text.contains('3') && text.contains('4'),
            "{language:?}: {text}"
        );
    }
}
