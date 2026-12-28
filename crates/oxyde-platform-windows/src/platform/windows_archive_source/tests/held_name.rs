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
    fs::write(&path, "another").unwrap();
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
