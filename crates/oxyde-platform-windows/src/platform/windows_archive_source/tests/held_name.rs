use super::*;
use std::fs;

/// Held as a copy is, except that its name may go.
fn held(path: &Path) -> File {
    fs::write(path, "content").unwrap();
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .open(path)
        .unwrap()
}

#[test]
fn a_name_leads_to_the_held_file_until_it_goes_or_changes() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("file");
    let file = held(&path);
    assert!(names(&path, &file));
    // Local: the handles of an operation fix the name, nothing is asked.
    assert!(leads_to(&folder.join("missing"), &file));

    let elsewhere = folder.join("renamed");
    fs::rename(&path, &elsewhere).unwrap();
    assert!(!names(&path, &file));
    assert!(names(&elsewhere, &file));
    // Of another length: Windows may give it the very dates of the first one.
    fs::write(&path, "another one").unwrap();
    assert!(!names(&path, &file));
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(!names(&path, &file));
    assert!(!names(&root.path().join("no folder").join("file"), &file));
}

/// Windows applies the sharing modes of a WSL folder to its own programs, not to those of the
/// distribution.
#[test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn native_a_copy_deleted_or_renamed_inside_wsl_is_noticed() {
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let root = tempfile::Builder::new()
        .prefix("oxyde-held-name-")
        .tempdir_in(format!(r"\\wsl.localhost\{distribution}\var\tmp"))
        .unwrap();
    let inside = format!(
        "/var/tmp/{}",
        root.path().file_name().unwrap().to_str().unwrap()
    );
    for script in ["rm file", "mv file renamed", "true"] {
        let path = root.path().join("file");
        fs::write(&path, "content").unwrap();
        // As operations hold a copy: neither writes nor deletion are shared.
        let file = open(&path, false).unwrap();
        assert!(leads_to(&path, &file));
        let done = std::process::Command::new("wsl.exe")
            .args([
                "-d",
                &distribution,
                "--cd",
                &inside,
                "--exec",
                "sh",
                "-c",
                script,
            ])
            .status();
        assert!(done.unwrap().success(), "{script}");
        assert_eq!(leads_to(&path, &file), script == "true", "{script}");
    }
}

/// WSL answers for its parent when asked about a folder through the handle that made it.
#[test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn native_a_folder_made_in_wsl_has_an_identity_of_its_own() {
    use super::super::{windows_file_moves, windows_no_reparse};
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let folder = format!(r"\\wsl.localhost\{distribution}\var\tmp");
    let root = tempfile::tempdir_in(folder).unwrap();
    let parent = windows_file_moves::hold_parent(root.path()).unwrap();
    let path = |name| root.path().join(name);
    let made = [
        (
            "journal",
            windows_file_moves::create_journal_directory(&parent, &path("journal"), false).unwrap(),
        ),
        (
            "ensured",
            windows_no_reparse::ensure_directory_relative(&parent, "ensured".as_ref())
                .unwrap()
                .0,
        ),
    ];
    for (name, made) in made {
        let made = identity(&made).unwrap();
        assert_ne!(made, identity(&parent).unwrap(), "{name}");
        let named = windows_file_moves::track_directory(&parent, &path(name)).unwrap();
        assert_eq!(made, identity(&named).unwrap(), "{name}");
    }
}

/// Gives the right to write back, even after a failure, for the folder to be removed.
struct Protected<'a>(&'a str, &'a Path);

impl Drop for Protected<'_> {
    fn drop(&mut self) {
        inside(self.0, self.1, "chmod 755 .");
    }
}

/// Runs `script` in the folder of the distribution shown as `shared`.
fn inside(distribution: &str, shared: &Path, script: &str) {
    let folder = format!("/var/tmp/{}", shared.file_name().unwrap().to_str().unwrap());
    let done = std::process::Command::new("wsl.exe")
        .args(["-d", distribution, "--cd", &folder, "--exec", "sh", "-c"])
        .arg(script)
        .status();
    assert!(done.unwrap().success(), "{script}");
}

#[test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn native_a_removal_wsl_refuses_is_noticed_and_any_other_is_not() {
    use super::super::{windows_file_moves, windows_no_reparse, windows_source_selection};
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let folder = format!(r"\\wsl.localhost\{distribution}\var\tmp");
    let root = tempfile::tempdir_in(folder).unwrap();
    let parent = windows_file_moves::hold_parent(root.path()).unwrap();
    let path = root.path().join("item");
    for directory in [false, true] {
        let make = || match directory {
            true => fs::create_dir(&path).unwrap(),
            false => fs::write(&path, "content").unwrap(),
        };
        let removed = || {
            // DELETE | FILE_READ_ATTRIBUTES, all sharing.
            let item = windows_no_reparse::open_entry(&parent, "item".as_ref(), 0x10080, 7);
            let item = item.unwrap();
            let identity = identity(&item).unwrap();
            windows_file_moves::remove(&item).unwrap();
            identity
        };
        make();
        let gone = removed();
        confirm_removal(&parent, &path, gone).unwrap();
        make();
        // Another program holds it: it goes with that program.
        let reader = windows_source_selection::track(&parent, &path).unwrap();
        let held = removed();
        confirm_removal(&parent, &path, held).unwrap();
        drop(reader);
        assert!(path.symlink_metadata().is_err());

        make();
        inside(&distribution, root.path(), "chmod 555 .");
        let protected = Protected(&distribution, root.path());
        let kept = removed();
        let refused = confirm_removal(&parent, &path, kept).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        // Nothing proves what cannot be looked at: here, a name too long to be asked for.
        confirm_removal(&parent, &root.path().join("n".repeat(300)), kept).unwrap_err();
        drop(protected);
        inside(&distribution, root.path(), "rm -r item");
    }
}
