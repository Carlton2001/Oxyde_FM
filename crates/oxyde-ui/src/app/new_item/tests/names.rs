use super::{numbered, split, NewItem};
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
