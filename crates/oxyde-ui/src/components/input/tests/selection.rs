use super::{autoscroll_steps, next_boundary, previous_boundary, span, word_around, word_drag};

#[test]
fn span_keeps_the_anchor_and_says_which_end_moves() {
    assert_eq!(span(4, 9), (4..9, false));
    assert_eq!(span(4, 1), (1..4, true));
    assert_eq!(span(4, 4), (4..4, false));
}

#[test]
fn boundaries_step_whole_graphemes_and_stop_at_the_ends() {
    let text = "aé👍🏽b";
    assert_eq!(next_boundary(text, 0), 1);
    assert_eq!(next_boundary(text, 1), 3);
    assert_eq!(next_boundary(text, 3), 11);
    assert_eq!(next_boundary(text, text.len()), text.len());
    assert_eq!(previous_boundary(text, 11), 3);
    assert_eq!(previous_boundary(text, 0), 0);
}

#[test]
fn autoscroll_speeds_up_with_the_distance_past_the_edge() {
    assert_eq!(autoscroll_steps(2.0, 16.0), 1);
    assert_eq!(autoscroll_steps(-40.0, 16.0), 3);
    assert_eq!(autoscroll_steps(5.0, 0.0), 6);
}

#[test]
fn a_word_is_letters_digits_and_underscores_else_one_character() {
    let text = "clé_2 - USB";
    assert_eq!(word_around(text, 0), 0..6);
    assert_eq!(word_around(text, 3), 0..6);
    assert_eq!(word_around(text, 6), 6..7);
    assert_eq!(word_around(text, 7), 7..8);
    assert_eq!(word_around(text, text.len()), 9..12);
    assert_eq!(word_around("", 0), 0..0);
}

#[test]
fn a_drag_after_a_double_click_keeps_the_word_and_grows_by_words() {
    let text = "one two three";
    let word = 4..7;
    // Inside the word, it alone stays selected.
    assert_eq!(word_drag(text, &word, 5), (4, 7));
    // Rightward, up to the end of the word under the pointer.
    assert_eq!(word_drag(text, &word, 9), (4, 13));
    // Over the space after the word, only that space joins.
    assert_eq!(word_drag(text, &word, 8), (4, 8));
    // Leftward, from the word's end back to the start of the word under the pointer.
    assert_eq!(word_drag(text, &word, 1), (7, 0));
    assert_eq!(word_drag(text, &word, 3), (7, 3));
}

#[test]
fn a_double_click_takes_a_word_with_its_separate_accents() {
    assert_eq!(super::word_around("e\u{301}te\u{301}.txt", 3), 0..7);
}
