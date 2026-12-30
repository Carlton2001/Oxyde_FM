use super::received;
use crate::i18n::I18n;

#[test]
fn the_question_says_what_the_program_receives() {
    let i18n = I18n::for_language(crate::i18n::Language::English);
    let files = |count: usize| -> Vec<String> {
        (0..count).map(|index| format!("/a/file {index}")).collect()
    };
    // Fluent isolates what it inserts.
    let lines = |files: Vec<String>, each| -> Vec<String> {
        received(&files, each, &i18n)
            .into_iter()
            .map(|line| line.replace(['\u{2068}', '\u{2069}'], ""))
            .collect()
    };
    assert!(lines(files(0), true).is_empty());
    assert_eq!(lines(files(1), true), ["It receives “file 0”."]);
    assert_eq!(lines(files(3), false), ["It receives 3 items."]);
    assert_eq!(
        lines(files(300), true),
        ["It receives 300 items.", "It starts once for each of them."]
    );
}
