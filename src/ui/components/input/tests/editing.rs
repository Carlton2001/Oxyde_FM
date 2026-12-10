use super::{next_word, previous_word_start};

#[test]
fn ctrl_left_reaches_the_start_of_the_word_before() {
    let text = "rapport final.pdf";
    assert_eq!(previous_word_start(text, text.len()), 14);
    assert_eq!(previous_word_start(text, 14), 8);
    assert_eq!(previous_word_start(text, 10), 8);
    assert_eq!(previous_word_start(text, 8), 0);
    assert_eq!(previous_word_start(text, 0), 0);
}

#[test]
fn ctrl_right_follows_the_platform() {
    let text = "rapport final.pdf";
    if cfg!(target_os = "windows") {
        assert_eq!(next_word(text, 0), 8);
        assert_eq!(next_word(text, 8), 14);
    } else {
        assert_eq!(next_word(text, 0), 7);
        assert_eq!(next_word(text, 7), 13);
    }
    assert_eq!(next_word(text, 14), text.len());
    assert_eq!(next_word(text, text.len()), text.len());
}

#[test]
fn words_keep_accents_and_ignore_separators() {
    let text = "été — 2026";
    assert_eq!(
        next_word(text, 0),
        if cfg!(target_os = "windows") { 10 } else { 5 }
    );
    assert_eq!(previous_word_start(text, text.len()), 10);
}
