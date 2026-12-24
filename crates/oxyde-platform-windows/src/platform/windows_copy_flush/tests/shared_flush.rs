use super::*;
use crate::systems::copy_durability::Pending;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;

fn written(path: &std::path::Path) -> File {
    let mut file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    file.write_all(&[7; 100_000]).unwrap();
    file
}

#[test]
fn a_batch_flushes_its_volume_through_the_handle_that_wrote_its_last_file() {
    let root = tempfile::tempdir().unwrap();
    let pending = Pending::default();
    for name in ["a", "b", "c"] {
        let file = written(&root.path().join(name));
        assert!(shares_device_flush(&file));
        assert!(write_out(&file));
        pending.record(&file).unwrap();
    }
    pending.flush().unwrap();
}

#[test]
fn a_flush_refused_by_the_system_is_reported_rather_than_taken_for_done() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a");
    drop(written(&path));
    let pending = Pending::default();
    // Without write access, Windows flushes nothing.
    pending.record(&File::open(&path).unwrap()).unwrap();
    assert!(pending.flush().is_err());
    assert!(!write_out(&File::open(&path).unwrap()));
}

#[test]
fn a_waiting_flush_is_due_after_a_moment_and_releases_the_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a");
    let pending = Pending::default();
    let file = File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    pending.record(&file).unwrap();
    drop(file);
    pending.flush_aged().unwrap();
    assert!(File::open(&path).is_err());
    std::thread::sleep(std::time::Duration::from_millis(300));
    pending.flush_aged().unwrap();
    assert!(File::open(&path).is_ok());
}
