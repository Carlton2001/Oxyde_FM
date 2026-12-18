use super::*;

#[test]
fn recognizes_windows_terminal_entries_by_their_class_only() {
    for verb in [
        "{9F156763-7844-4DC4-B2B1-901F640F5155}",
        "{9f156763-7844-4dc4-b2b1-901f640f5155}",
        "{02DB545A-3E20-46DE-83A5-1329B1E88B6B}",
    ] {
        assert!(is_open_terminal_verb(verb), "{verb}");
    }
    for verb in [
        "9F156763-7844-4DC4-B2B1-901F640F5155",
        "{9F156763-7844-4DC4-B2B1-901F640F5156}",
        "{6A1F6B13-3B82-48A1-9E06-7BB0A6D0BFFD}",
        "OpenTerminalHere",
        "git_shell",
    ] {
        assert!(!is_open_terminal_verb(verb), "{verb}");
    }
    for class in OPEN_TERMINAL_HERE {
        assert!(GUID::try_from(class).is_ok(), "{class}");
    }
}

#[test]
#[ignore = "Requires Windows Terminal installed, in a desktop session"]
fn more_options_leaves_the_terminal_entry_to_oxyde() {
    assert!(offers());
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().to_string_lossy().into_owned();
    for background in [false, true] {
        let items = super::super::windows_shell::menu_session::read(
            std::slice::from_ref(&folder),
            background,
        )
        .unwrap()
        .items;
        assert!(
            !items
                .iter()
                .any(|item| item.verb.as_deref().is_some_and(is_open_terminal_verb)),
            "{:?}",
            items.iter().map(|item| &item.label).collect::<Vec<_>>()
        );
    }
}
