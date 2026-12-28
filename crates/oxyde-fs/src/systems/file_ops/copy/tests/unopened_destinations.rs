use super::*;
use std::os::unix::fs::PermissionsExt;

/// Two sources that would replace the same file are refused before anything is copied, even
/// where the folder that holds it cannot be opened.
#[test]
fn a_name_taken_twice_is_refused_in_a_folder_that_cannot_be_opened() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("album");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("photo.jpg"), "kept").unwrap();
    if rustix::process::geteuid().is_root() {
        return;
    }
    let mode = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode));
    mode(0).unwrap();
    let photo = folder.join("photo.jpg");
    let check = |files: &[&PathBuf], asks| {
        let files = files.iter().copied();
        validate(root.path(), [&folder].into_iter(), files, asks, &mut || {
            Ok(())
        })
    };
    let once = check(&[&photo], true);
    let twice = check(&[&photo, &photo], true);
    let unasked = check(&[&photo], false);
    mode(0o755).unwrap();
    once.unwrap();
    let twice = twice.unwrap_err().to_string();
    assert!(
        TransferDestinationCollision::from_message(&twice).is_some(),
        "{twice}"
    );
    assert_eq!(unasked.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
}
