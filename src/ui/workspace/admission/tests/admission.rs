use super::Admission;
use crate::ui::platform::{FileTypeFilter, FileTypePattern};
use oxyde_platform_api::models::FileEntry;
use std::collections::HashMap;
use std::sync::Arc;

fn entry(name: &str, is_dir: bool) -> FileEntry {
    FileEntry {
        name: name.into(),
        path: format!("/f/{name}"),
        is_dir,
        ..Default::default()
    }
}

fn sample() -> Vec<FileEntry> {
    vec![
        entry("b10.txt", false),
        entry("Photos", true),
        entry("b2.png", false),
        entry("archive", true),
        entry("a.TXT", false),
    ]
}

fn admitted(admission: &Admission, mime_matches: &dyn Fn(&str, &str) -> bool) -> Vec<String> {
    let matcher = admission.matcher(mime_matches);
    sample()
        .into_iter()
        .filter(|entry| matcher.admits(entry))
        .map(|entry| entry.name)
        .collect()
}

fn no_mime(_: &str, _: &str) -> bool {
    false
}

#[test]
fn the_request_admits_folders_always_and_files_of_the_type_shown() {
    let folders = Admission {
        folders_only: true,
        ..Default::default()
    };
    assert_eq!(admitted(&folders, &no_mime), ["Photos", "archive"]);
    // Shell patterns keep case, as GTK's do, except on Windows, where names have
    // none; MIME types come from the files read.
    let typed = Admission {
        types: Some(FileTypeFilter {
            name: "Text".into(),
            patterns: vec![
                FileTypePattern::Glob("*.txt".into()),
                FileTypePattern::MimeType("image/*".into()),
            ],
        }),
        content_types: Arc::new(HashMap::from([
            ("/f/b2.png".to_owned(), "image/png"),
            ("/f/a.TXT".to_owned(), "text/plain"),
        ])),
        ..Default::default()
    };
    let media = |mime: &str, pattern: &str| {
        pattern
            .strip_suffix("/*")
            .is_some_and(|media| mime.starts_with(media))
    };
    if cfg!(target_os = "windows") {
        assert_eq!(
            admitted(&typed, &media),
            ["b10.txt", "Photos", "b2.png", "archive", "a.TXT"]
        );
    } else {
        assert_eq!(
            admitted(&typed, &media),
            ["b10.txt", "Photos", "b2.png", "archive"]
        );
    }
    // A filter without rules lets no file through.
    let empty = Admission {
        types: Some(FileTypeFilter {
            name: "None".into(),
            patterns: Vec::new(),
        }),
        ..Default::default()
    };
    assert_eq!(admitted(&empty, &no_mime), ["Photos", "archive"]);
}
