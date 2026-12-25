use super::*;
use crate::i18n::Language;

fn lost(files: &[(&str, Loss)]) -> LostFiles {
    LostFiles::told(files.iter().map(|(path, loss)| (path.to_string(), *loss)))
}

/// Without the marks Fluent puts around values.
fn told(files: &[(&str, Loss)], most: usize) -> Vec<String> {
    let i18n = I18n::for_language(Language::English);
    let roots = Roots::new(&["/home/photos".into()]);
    lines(&lost(files), most, &roots, &i18n)
        .into_iter()
        .map(|line| line.replace(['\u{2068}', '\u{2069}'], ""))
        .collect()
}

#[cfg(unix)]
#[::core::prelude::v1::test]
fn a_file_lost_is_named_with_its_folder() {
    assert_eq!(
        told(&[("/home/photos/2025/beach.jpg", Loss::Gone)], 1),
        ["“beach.jpg” is no longer in 2025"]
    );
    assert_eq!(
        told(&[("/home/photos/2025/beach.jpg", Loss::Changed)], 1),
        ["“beach.jpg” was modified in 2025"]
    );
    // In the searched folder itself.
    assert_eq!(
        told(&[("/home/photos/beach.jpg", Loss::Gone)], 1),
        ["“beach.jpg” is no longer in /home/photos"]
    );
}

#[::core::prelude::v1::test]
fn several_files_lost_are_named_or_only_counted() {
    let files = [("a/x", Loss::Gone), ("b/x", Loss::Changed)];
    assert_eq!(
        told(&files, 2),
        ["“x” is no longer in a", "“x” was modified in b"]
    );
    assert_eq!(
        told(&files, 1),
        ["2 files of this group are gone or were modified"]
    );
    assert_eq!(paths(&lost(&files)), "a/x\nb/x");
}
