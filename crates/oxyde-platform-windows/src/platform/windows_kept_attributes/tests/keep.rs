use super::*;
use std::fs::{self, FileTimes, OpenOptions};
use std::os::windows::fs::{FileTimesExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime};

fn rights(path: &Path) -> String {
    let shown = std::process::Command::new("icacls")
        .arg(path)
        .output()
        .unwrap();
    assert!(shown.status.success(), "{shown:?}");
    // The lines are aligned on the length of the name.
    let shown = String::from_utf8_lossy(&shown.stdout).replace(&*path.to_string_lossy(), "");
    let lines: Vec<_> = shown.lines().map(str::trim).collect();
    lines.join("\n")
}

fn icacls(path: &Path, arguments: &[&str]) {
    let done = std::process::Command::new("icacls")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

fn stream(path: &Path, name: &str) -> std::path::PathBuf {
    format!("{}:{name}", path.display()).into()
}

#[test]
fn a_rewritten_file_keeps_what_the_user_gave_to_the_one_it_replaces() {
    let root = tempfile::tempdir().unwrap();
    let (first, second) = (root.path().join("original"), root.path().join("rewritten"));
    for closed in [false, true] {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let original = OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(FILE_ATTRIBUTE_HIDDEN.0)
            .open(&first)
            .unwrap();
        original
            .set_times(FileTimes::new().set_created(created))
            .unwrap();
        drop(original);
        fs::write(stream(&first, "notes"), b"mine").unwrap();
        fs::write(stream(&first, "empty"), b"").unwrap();
        fs::write(stream(&first, "Zone.Identifier"), b"mark").unwrap();
        // Everyone may read; then nothing comes from the folder any more.
        icacls(&first, &["/grant", "*S-1-1-0:R"]);
        if closed {
            icacls(&first, &["/inheritance:d"]);
        }
        fs::write(&second, b"content").unwrap();
        assert_ne!(rights(&first), rights(&second));
        let original = File::open(&first).unwrap();
        // As the rebuild holds it: nobody else writes to it.
        let rewritten = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(1)
            .open(&second)
            .unwrap();
        keep(&original, &rewritten);
        drop((original, rewritten));
        assert_eq!(rights(&first), rights(&second));
        let metadata = fs::metadata(&second).unwrap();
        assert_ne!(metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0, 0);
        assert_eq!(metadata.created().unwrap(), created);
        assert_eq!(fs::read(&second).unwrap(), b"content");
        assert_eq!(fs::read(stream(&second, "notes")).unwrap(), b"mine");
        assert_eq!(fs::read(stream(&second, "empty")).unwrap(), b"");
        // Its caller checks it first.
        assert!(!stream(&second, "Zone.Identifier").exists());
        fs::remove_file(&first).unwrap();
        fs::remove_file(&second).unwrap();
    }
}

#[test]
fn a_stream_that_cannot_be_copied_whole_is_left_out() {
    struct Cut(bool);
    impl Read for Cut {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                return Err(io::ErrorKind::StorageFull.into());
            }
            buffer[0] = b'x';
            Ok(1)
        }
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("rewritten");
    fs::write(&path, b"content").unwrap();
    let name: Vec<u16> = ":notes:$DATA".encode_utf16().collect();
    let rewritten = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let error = copy_stream(Cut(false), &rewritten, &name).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert!(stream_names(&rewritten).unwrap().is_empty());
    copy_stream(&b"whole"[..], &rewritten, &name).unwrap();
    drop(rewritten);
    assert_eq!(fs::read(stream(&path, "notes")).unwrap(), b"whole");
    assert_eq!(fs::read(&path).unwrap(), b"content");
}

#[test]
fn a_file_without_anything_of_its_own_changes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let (first, second) = (root.path().join("original"), root.path().join("rewritten"));
    fs::write(&first, b"before").unwrap();
    fs::write(&second, b"after").unwrap();
    let before = rights(&second);
    keep(&File::open(&first).unwrap(), &File::open(&second).unwrap());
    assert_eq!(rights(&second), before);
    assert_eq!(fs::read(&second).unwrap(), b"after");
    assert!(stream_names(&File::open(&second).unwrap())
        .unwrap()
        .is_empty());
}
