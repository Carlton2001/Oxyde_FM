use super::*;

/// The arrows asked from a listing of `root`, hidden and system folders included, as the
/// sidebar reads them.
fn from_listing(root: &Path) -> std::collections::BTreeMap<String, bool> {
    let text = path_text::encode(root);
    let (entries, _) =
        crate::commands::io::read_local_entries(root, &text, true, true, None).unwrap();
    let folders = entries
        .into_iter()
        .filter(|entry| entry.is_dir)
        .map(|entry| entry.path)
        .collect();
    subfolder_arrows(&text, folders, &AtomicBool::new(false))
        .unwrap()
        .into_iter()
        .collect()
}

fn from_sidebar(root: &Path) -> std::collections::BTreeMap<String, bool> {
    get_sidebar_nodes_blocking(path_text::encode(root), &Default::default())
        .unwrap()
        .into_iter()
        .map(|node| (node.path, node.has_subdirs))
        .collect()
}

/// Keeps the user out of `folder`, or lets them in again.
fn close(folder: &Path, closed: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if closed { 0o000 } else { 0o755 };
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(windows)]
    {
        let change = if closed {
            ["/deny", "*S-1-1-0:(RD)"]
        } else {
            ["/remove:d", "*S-1-1-0"]
        };
        let done = std::process::Command::new("icacls")
            .arg(folder)
            .args(change)
            .output()
            .unwrap();
        assert!(done.status.success());
    }
}

fn link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let done = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(done.status.success());
    }
}

#[test]
fn a_listing_gives_the_arrows_of_the_sidebar() {
    let root = tempfile::tempdir().unwrap();
    let at = |name: &str| root.path().join(name);
    fs::create_dir_all(at("full").join("inner")).unwrap();
    fs::create_dir(at("empty")).unwrap();
    fs::create_dir(at("files")).unwrap();
    fs::write(at("files").join("note.txt"), b"text").unwrap();
    fs::write(at("file.txt"), b"text").unwrap();
    fs::create_dir_all(at(".hidden").join("inner")).unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("attrib")
        .args(["+h", "+s"])
        .arg(at(".hidden"))
        .status()
        .unwrap()
        .success());
    link(&at("full"), &at("to full"));
    link(&at("empty"), &at("to empty"));
    fs::create_dir(at("gone")).unwrap();
    link(&at("gone"), &at("to gone"));
    fs::remove_dir(at("gone")).unwrap();
    // Holds a link to a folder, which counts as one under Unix alone.
    fs::create_dir(at("links")).unwrap();
    link(&at("full"), &at("links").join("to full"));
    fs::create_dir_all(at("closed").join("inner")).unwrap();
    close(&at("closed"), true);

    let (listed, sidebar) = (from_listing(root.path()), from_sidebar(root.path()));
    close(&at("closed"), false);

    assert_eq!(listed, sidebar);
    let arrow = |name: &str| listed.get(&path_text::encode(&at(name))).copied();
    assert_eq!(arrow("full"), Some(true));
    assert_eq!(arrow("empty"), Some(false));
    assert_eq!(arrow("files"), Some(false));
    assert_eq!(arrow(".hidden"), Some(true));
    assert_eq!(arrow("to full"), Some(true));
    assert_eq!(arrow("to empty"), Some(false));
    assert_eq!(arrow("file.txt"), None);
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_gets_its_arrow() {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    fs::create_dir_all(folder.join("inner")).unwrap();
    let listed = from_listing(root.path());
    assert_eq!(listed, from_sidebar(root.path()));
    assert_eq!(listed.get(&path_text::encode(&folder)), Some(&true));
}

#[test]
fn a_folder_out_of_reach_or_a_check_stopped_answers_nothing() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir_all(folder.join("inner")).unwrap();
    let asked = || vec![path_text::encode(&folder.join("inner"))];
    let text = path_text::encode(&folder);
    assert!(subfolder_arrows(&text, asked(), &AtomicBool::new(true)).is_err());
    assert_eq!(
        subfolder_arrows(&text, asked(), &AtomicBool::new(false)).unwrap(),
        [(asked().remove(0), false)]
    );
    fs::remove_dir_all(&folder).unwrap();
    assert!(subfolder_arrows(&text, asked(), &AtomicBool::new(false)).is_err());
}
