use super::{languages, on_kde, templates, Entry};
use crate::platform::linux_templates::DocumentTemplate;
use std::fs;
use std::path::{Path, PathBuf};

fn write_entry(data: &Path, file: &str, text: &str) {
    let folder = data.join("templates");
    fs::create_dir_all(folder.join(".source")).unwrap();
    fs::write(folder.join(file), text).unwrap();
}

fn source(data: &Path, name: &str) {
    fs::create_dir_all(data.join("templates/.source")).unwrap();
    fs::write(data.join("templates/.source").join(name), "x").unwrap();
}

fn files(templates: &[DocumentTemplate]) -> Vec<(String, String, PathBuf)> {
    templates
        .iter()
        .map(|template| match template {
            DocumentTemplate::File { label, path, name } => {
                (label.clone(), name.clone(), path.clone())
            }
            DocumentTemplate::Folder { .. } => panic!("no folders among KDE's templates"),
        })
        .collect()
}

fn fr() -> Vec<String> {
    vec!["fr_FR".into(), "fr".into()]
}

#[test]
fn plasma_is_recognized_in_the_desktop_list() {
    assert!(on_kde("KDE"));
    assert!(on_kde("ubuntu:kde"));
    assert!(!on_kde("GNOME"));
    assert!(!on_kde(""));
}

#[test]
fn locales_follow_language_then_lc_messages() {
    let env = |values: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    };
    assert_eq!(languages(env(&[("LANG", "fr_FR.UTF-8")])), ["fr_FR", "fr"]);
    assert_eq!(
        languages(env(&[
            ("LANGUAGE", "de_CH:en"),
            ("LC_ALL", "sr_RS.UTF-8@latin"),
            ("LANG", "fr_FR")
        ])),
        [
            "de_CH",
            "de",
            "en",
            "sr_RS@latin",
            "sr_RS",
            "sr@latin",
            "sr"
        ]
    );
    assert!(languages(env(&[("LANG", "C.UTF-8")])).is_empty());
}

#[test]
fn entries_are_read_from_the_desktop_entry_group_with_escapes() {
    let entry = Entry::parse(
        "# comment\n[Other]\nName=Wrong\n[Desktop Entry]\nName = Text File...\nName[fr]=Fichier\\stexte…\nName=Ignored\n",
    );
    assert_eq!(entry.get("Name"), Some("Text File..."));
    assert_eq!(entry.localized("Name", &fr()), Some("Fichier texte…"));
    assert_eq!(
        entry.localized("Name", &["de".into()]),
        Some("Text File...")
    );
}

#[test]
fn templates_are_named_after_their_label_and_the_source_suffix() {
    let data = tempfile::tempdir().unwrap();
    source(data.path(), "TextFile.txt");
    source(data.path(), "Archive.tar.gz");
    write_entry(
        data.path(),
        "TextFile.desktop",
        "[Desktop Entry]\nType=Link\nName=Text File...\nName[fr]=Fichier texte...\nURL=.source/TextFile.txt\n",
    );
    write_entry(
        data.path(),
        "Archive.desktop",
        "[Desktop Entry]\nType=Link\nURL=.source/Archive.tar.gz\n",
    );
    let found = files(&templates(&[data.path().into()], &fr()));
    let folder = data.path().join("templates");
    assert_eq!(
        found,
        [
            (
                "Archive".into(),
                "Archive.tar.gz".into(),
                folder.join(".source/Archive.tar.gz")
            ),
            (
                "Fichier texte".into(),
                "Fichier texte.txt".into(),
                folder.join(".source/TextFile.txt")
            ),
        ]
    );
}

#[test]
fn the_users_file_hides_the_systems_even_when_hidden() {
    let user = tempfile::tempdir().unwrap();
    let system = tempfile::tempdir().unwrap();
    for data in [user.path(), system.path()] {
        source(data, "Note.md");
        source(data, "Plan.odg");
    }
    write_entry(
        system.path(),
        "Note.desktop",
        "[Desktop Entry]\nType=Link\nName=System note\nURL=.source/Note.md\n",
    );
    write_entry(
        user.path(),
        "Note.desktop",
        "[Desktop Entry]\nType=Link\nName=My note\nURL=.source/Note.md\n",
    );
    write_entry(
        system.path(),
        "Plan.desktop",
        "[Desktop Entry]\nType=Link\nName=Plan\nURL=.source/Plan.odg\n",
    );
    write_entry(
        user.path(),
        "Plan.desktop",
        "[Desktop Entry]\nType=Link\nName=Plan\nURL=.source/Plan.odg\nHidden=true\n",
    );
    let found = files(&templates(&[user.path().into(), system.path().into()], &[]));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "My note");
    assert_eq!(found[0].2, user.path().join("templates/.source/Note.md"));
}

#[test]
fn links_folders_actions_and_oxydes_own_items_are_left_out() {
    let data = tempfile::tempdir().unwrap();
    let absolute = tempfile::tempdir().unwrap();
    fs::write(absolute.path().join("Absolute.txt"), "x").unwrap();
    source(data.path(), "URL.desktop");
    source(data.path(), "EmptyFile");
    fs::create_dir_all(data.path().join("templates/.source/EmptyDir")).unwrap();
    let link =
        |name: &str, url: &str| format!("[Desktop Entry]\nType=Link\nName={name}\nURL={url}\n");
    write_entry(
        data.path(),
        "linkURL.desktop",
        &link("Link to Location (URL)...", ".source/URL.desktop"),
    );
    write_entry(
        data.path(),
        "linkPath.desktop",
        &link("Link to File or Directory...", "__CREATE_SYMLINK__"),
    );
    write_entry(
        data.path(),
        "Directory.desktop",
        &link("Folder...", ".source/EmptyDir"),
    );
    write_entry(
        data.path(),
        "EmptyFile.desktop",
        &link("Empty File...", ".source/EmptyFile"),
    );
    write_entry(
        data.path(),
        "Folder.desktop",
        &link("Another folder", ".source/EmptyDir"),
    );
    write_entry(
        data.path(),
        "Web.desktop",
        &link("Web", "https://example.org/a.txt"),
    );
    write_entry(
        data.path(),
        "Missing.desktop",
        &link("Missing", ".source/missing.txt"),
    );
    write_entry(
        data.path(),
        "App.desktop",
        "[Desktop Entry]\nType=Application\nName=App\nExec=true\n",
    );
    write_entry(
        data.path(),
        "NoShow.desktop",
        &format!("{}NoDisplay=true\n", link("No show", ".source/EmptyFile")),
    );
    write_entry(
        data.path(),
        "Absolute.desktop",
        &link(
            "Absolute",
            &format!("file://{}", absolute.path().join("Absolute.txt").display()),
        ),
    );
    let found = files(&templates(&[data.path().into()], &[]));
    assert_eq!(
        found,
        [(
            "Absolute".into(),
            "Absolute.txt".into(),
            absolute.path().join("Absolute.txt")
        )]
    );
}
