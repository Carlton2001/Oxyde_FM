use super::{accepts_click, accepts_key};
use gpui::{KeyDownEvent, Keystroke};

fn key(keystroke: &'static str, is_held: bool) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke::parse(keystroke).unwrap(),
        is_held,
        prefer_character_input: false,
    }
}

#[test]
fn a_held_key_presses_only_once() {
    for name in ["enter", "space"] {
        assert_eq!(accepts_key(&key(name, false)), Some(true));
        // Taken all the same: nothing under the button may answer to it.
        assert_eq!(accepts_key(&key(name, true)), Some(false));
    }
    assert_eq!(accepts_key(&key("ctrl-enter", false)), None);
    assert_eq!(accepts_key(&key("escape", false)), None);
}

#[test]
fn a_double_click_presses_only_once() {
    assert!(accepts_click(false, 1));
    assert!(!accepts_click(false, 2));
    assert!(!accepts_click(false, 3));
    assert!(!accepts_click(true, 1));
}
