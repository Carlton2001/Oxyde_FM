use super::*;
use std::os::unix::fs::PermissionsExt;

/// Of two sources of one name, only one takes it, even where the folder that holds it cannot
/// be opened.
#[test]
fn a_name_is_taken_once_in_a_folder_that_cannot_be_opened() {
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
    let take = |asks: bool| {
        let asks = |_: &Path| asks;
        let mut places = Destinations::new(root.path(), &asks).unwrap();
        [0; 2].map(|_| places.take(&photo, false, &mut || Ok(())))
    };
    let (asked, unasked) = (take(true), take(false));
    mode(0o755).unwrap();
    assert_eq!(asked.map(Result::unwrap), [true, false]);
    let refused = unasked.map(|taken| taken.unwrap_err().kind());
    assert_eq!(refused, [io::ErrorKind::PermissionDenied; 2]);
}
