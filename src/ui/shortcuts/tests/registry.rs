use super::{Chord, Command};
use crate::ui::i18n::I18n;
use gpui::{Keystroke, Modifiers};
use oxyde_config::models::preferences::Language;

fn stroke(chord: &Chord) -> Keystroke {
    Keystroke {
        modifiers: Modifiers {
            control: chord.ctrl,
            alt: chord.alt,
            shift: chord.shift.unwrap_or(false),
            ..Default::default()
        },
        key: chord.key.into(),
        key_char: None,
    }
}

#[test]
fn every_chord_types_its_own_command_only() {
    for command in Command::ALL {
        for chord in command.chords() {
            assert_eq!(Command::find(&stroke(chord)), Some(command), "{chord:?}");
        }
    }
}

#[test]
fn labels_follow_the_language() {
    let french = I18n::for_language(Language::French);
    assert_eq!(Command::NewFolder.label(&french), "Ctrl+Maj+N");
    assert_eq!(Command::Delete.label(&french), "Suppr");
    let properties = if cfg!(target_os = "windows") {
        "Alt+Entrée"
    } else {
        "Ctrl+I"
    };
    assert_eq!(Command::Properties.label(&french), properties);
    let german = I18n::for_language(Language::German);
    assert_eq!(Command::NewFolder.label(&german), "Strg+Umschalt+N");
    let english = I18n::for_language(Language::English);
    assert_eq!(Command::Refresh.labels(&english), "F5 / Ctrl+R");
    assert_eq!(Command::Back.label(&english), "Alt+←");
    assert_eq!(Command::CalculateSizes.label(&english), "Alt+Shift+S");
}

#[test]
fn shift_is_free_where_a_layout_needs_it() {
    let full_stop = Keystroke {
        modifiers: Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        },
        key: ".".into(),
        key_char: None,
    };
    assert_eq!(Command::find(&full_stop), Some(Command::Terminal));
}

#[test]
fn menus_find_their_entries_in_every_language() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let label = i18n.text(crate::ui::i18n::Message::Rename);
        assert_eq!(Command::of_menu_label(&label, &i18n), Some(Command::Rename));
    }
}
