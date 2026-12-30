use super::super::headless_tests::with_app_until;
use super::*;

fn i18n(language: Language) -> I18n {
    I18n::for_language(language)
}

fn symbolic(name: &str, beside: bool, counter: usize, language: Language) -> OsString {
    symbolic_name(OsStr::new(name), beside, counter, &i18n(language))
}

fn shortcut(name: &str, beside: bool, counter: usize, language: Language) -> OsString {
    shortcut_name(OsStr::new(name), false, beside, counter, &i18n(language))
}

#[::core::prelude::v1::test]
fn a_link_beside_its_item_is_named_as_nautilus_names_it() {
    let french = Language::French;
    assert_eq!(
        symbolic("notes.txt", true, 0, french),
        "Lien vers notes.txt"
    );
    assert_eq!(
        symbolic("notes.txt", true, 1, french),
        "Lien vers notes.txt (2)"
    );
    assert_eq!(
        symbolic("notes.txt", true, 2, french),
        "Lien vers notes.txt (3)"
    );
    assert_eq!(
        symbolic("a", true, 0, Language::German),
        "Verknüpfung mit a"
    );
    // One wording in Spanish, numbered or not.
    assert_eq!(symbolic("a", true, 0, Language::Spanish), "Enlace a a");
    assert_eq!(symbolic("a", true, 1, Language::Spanish), "Enlace a a (2)");
}

#[::core::prelude::v1::test]
fn a_link_in_another_folder_keeps_the_name_while_it_is_free() {
    let english = Language::English;
    assert_eq!(symbolic("notes.txt", false, 0, english), "notes.txt");
    assert_eq!(
        symbolic("notes.txt", false, 1, english),
        "Link to notes.txt"
    );
    assert_eq!(
        symbolic("notes.txt", false, 2, english),
        "Link to notes.txt (2)"
    );
}

#[::core::prelude::v1::test]
fn a_shortcut_is_named_as_explorer_names_it() {
    let french = Language::French;
    for beside in [true, false] {
        assert_eq!(
            shortcut("notes.txt", beside, 0, french),
            "notes.txt - Raccourci.lnk"
        );
        assert_eq!(
            shortcut("notes.txt", beside, 1, french),
            "notes.txt - Raccourci (2).lnk"
        );
    }
    assert_eq!(
        shortcut("Data (D)", false, 0, Language::Italian),
        "Data (D) - Collegamento.lnk"
    );
}

#[::core::prelude::v1::test]
fn a_shortcut_to_a_shortcut_is_a_copy_under_its_own_name() {
    let english = i18n(Language::English);
    let name =
        |beside, counter| shortcut_name(OsStr::new("Tool.lnk"), true, beside, counter, &english);
    assert_eq!(name(true, 0), "Tool (2).lnk");
    assert_eq!(name(false, 0), "Tool.lnk");
    assert_eq!(name(false, 1), "Tool (2).lnk");
}

#[::core::prelude::v1::test]
fn a_drive_and_a_share_take_names_a_file_can_have() {
    let request = |target: &str, label: Option<&str>| LinkRequest {
        target: target.into(),
        folder: "/".into(),
        label: label.map(str::to_owned),
        place: None,
    };
    assert_eq!(
        target_name(&request("D:\\", Some("Work/Data (D:)"))),
        "Work_Data (D)"
    );
    #[cfg(windows)]
    assert_eq!(
        target_name(&request("\\\\server\\share", None)),
        "share (server)"
    );
}

#[::core::prelude::v1::test]
fn a_name_too_long_is_shortened_before_its_extension() {
    let long = format!("{}.txt", "é".repeat(200));
    let name = shortcut(&long, false, 0, Language::French);
    assert!(units(&name) <= 255);
    let name = name.to_string_lossy();
    assert!(name.starts_with('é'), "{name}");
    assert!(name.ends_with(".txt - Raccourci.lnk"), "{name}");
    // Characters are never cut in two.
    assert!(!name.contains('\u{FFFD}'), "{name}");
}

#[cfg(unix)]
#[::core::prelude::v1::test]
fn a_name_that_is_not_text_keeps_its_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let name = symbolic_name(
        OsStr::from_bytes(b"caf\xe9"),
        true,
        0,
        &i18n(Language::English),
    );
    assert_eq!(name.as_bytes(), b"Link to caf\xe9");
}

#[::core::prelude::v1::test]
fn only_local_places_take_links() {
    let here = std::env::temp_dir();
    assert!(linkable(&here.to_string_lossy()));
    for elsewhere in [
        "trash://",
        "search://x",
        "smb://server/share",
        "__network_vincinity__",
    ] {
        assert!(!linkable(elsewhere), "{elsewhere}");
    }
}

/// The whole action: each item gets its link beside it, under one entry of the history.
#[::core::prelude::v1::test]
fn several_items_get_their_links_under_one_history_entry() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().to_path_buf();
    let file = folder.join("notes.txt");
    std::fs::write(&file, b"notes").unwrap();
    let sub = folder.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let paths = [&file, &sub]
        .map(|path| path.to_string_lossy().into_owned())
        .to_vec();
    with_app_until(move |app, cx| {
        app.handle = Some(cx.entity());
        cx.set_global(I18n::for_language(Language::English));
        app.create_links_beside(paths, cx);
        let history = app.history.clone();
        let executor = cx.background_executor().clone();
        async move {
            for _ in 0..500 {
                if history.summary().undo.is_some() {
                    break;
                }
                executor.timer(std::time::Duration::from_millis(10)).await;
            }
            let entry = oxyde_fs::commands::ops::undo_last_action(&history)
                .await
                .unwrap()
                .unwrap();
            let made: Vec<_> = entry
                .details
                .new_links
                .iter()
                .map(|link| {
                    link.path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            let expected = if cfg!(windows) {
                ["notes.txt - Shortcut.lnk", "sub - Shortcut.lnk"]
            } else {
                ["Link to notes.txt", "Link to sub"]
            };
            assert_eq!(made, expected);
            assert!(std::fs::read_dir(&folder).unwrap().count() == 2);
            assert_eq!(std::fs::read(&file).unwrap(), b"notes");
        }
    });
}
