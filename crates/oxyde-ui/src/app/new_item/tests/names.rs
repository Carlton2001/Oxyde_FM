use super::{new_folder_transaction, numbered, split, NewItem};
use crate::i18n::{I18n, Language};
use crate::platform::ProtectedChange;
use std::path::Path;

#[test]
fn a_document_is_numbered_before_its_extension() {
    let i18n = I18n::for_language(Language::English);
    let names = |name: &str| {
        let (stem, extension) = split(name);
        [0, 1].map(|counter| numbered(&stem, &extension, counter, &i18n))
    };
    let [first, second] = names("Letter.docx");
    assert_eq!(first, "Letter.docx");
    assert!(second.starts_with("Letter") && second.ends_with(".docx") && second != first);
    // No bidirectional mark goes into a file name.
    assert!(!second.contains(['\u{2068}', '\u{2069}']), "{second:?}");
    let [first, second] = names("Makefile");
    assert_eq!(first, "Makefile");
    assert!(second.starts_with("Makefile") && !second.contains('.'));
}

#[test]
fn new_items_change_their_folder_as_files_or_as_folders() {
    let folder = Path::new("protected");
    assert!(matches!(
        NewItem::Folder.change(folder),
        ProtectedChange::AddFolder { folder: changed } if changed == folder
    ));
    assert!(matches!(
        NewItem::EmptyFile.change(folder),
        ProtectedChange::AddFile { folder: changed } if changed == folder
    ));
}

#[test]
fn a_folder_whose_name_is_not_unicode_takes_new_items_which_undo_removes() {
    use oxyde_core::utils::path_text::{decode, encode};
    #[cfg(unix)]
    let name: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(b"caf\xE9".to_vec());
    #[cfg(windows)]
    let name: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x63, 0xD800]);
    let root = tempfile::tempdir().unwrap();
    let place = root.path().join(name);
    std::fs::create_dir(&place).unwrap();
    let folder = encode(&place);
    let i18n = I18n::for_language(Language::English);
    let create = |item: NewItem| item.create(&folder, &i18n).unwrap().unwrap();
    assert!(create(NewItem::EmptyFile).path.is_file());
    let made = create(NewItem::Folder);
    assert!(made.path.is_dir() && made.path.parent() == Some(&place));
    let text = encode(&made.path);
    // The listing finds the tab it was created in by the parent of that text.
    assert_eq!(Path::new(&text).parent(), Some(Path::new(&folder)));
    let history = oxyde_fs::models::HistoryManager::default();
    history.push(new_folder_transaction(&text, made.identity, folder.clone()));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let undo = oxyde_fs::commands::ops::undo_last_action(&history);
    runtime.block_on(undo).unwrap().unwrap();
    assert!(!made.path.exists());
    let redo = oxyde_fs::commands::ops::redo_last_action(&history);
    runtime.block_on(redo).unwrap().unwrap();
    assert!(decode(&text).is_dir());
}

#[test]
fn names_already_taken_are_never_given_twice() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for item in [NewItem::Folder, NewItem::EmptyFile] {
            let names: std::collections::HashSet<_> =
                (0..20).map(|counter| item.name(counter, &i18n)).collect();
            assert_eq!(names.len(), 20, "{language:?}");
        }
    }
}
