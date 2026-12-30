use super::*;
use std::path::PathBuf;
use std::time::Duration;

fn source(path: &Path) -> File {
    platform().open_archive_source(path, false).unwrap()
}

/// Any program may date a file that others only read.
fn date(path: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    let mut options = File::options();
    let file = options.access_mode(FILE_WRITE_ATTRIBUTES).open(path);
    let date = SystemTime::now() - Duration::from_secs(3600);
    file.unwrap().set_modified(date).unwrap();
}

/// The path may be a link of a local drive to the share.
#[test]
fn a_file_of_a_share_opened_by_a_local_path_is_not_taken_for_closed() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["first", "second"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, "archive").unwrap();
    }
    let local = root.path().to_str().unwrap().replacen(":\\", "$\\", 1);
    let share = PathBuf::from(format!(r"\\localhost\{local}"));
    let here = paths.each_ref().map(|path| source(path));
    let unchanged = Unchanged::since_now(&paths[0], &here).unwrap();
    assert!(unchanged.closed);
    date(&paths[1]);
    assert!(unchanged.holds().unwrap());
    drop((here, unchanged));
    if share.read_dir().is_err() {
        // Without the administrative shares.
        return;
    }
    let files = [source(&paths[0]), source(&share.join("second"))];
    let unchanged = Unchanged::since_now(&paths[0], &files).unwrap();
    assert!(!unchanged.closed);
    assert!(unchanged.holds().unwrap());
    date(&paths[1]);
    assert!(!unchanged.holds().unwrap());
}
