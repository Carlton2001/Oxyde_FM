//! Transfers to a volume that holds neither links nor lasting file identities.
use super::*;

struct Volume(tempfile::TempDir);

fn volume() -> Volume {
    let volume = std::env::var_os("OXYDE_TEST_EXFAT").expect("set OXYDE_TEST_EXFAT");
    Volume(tempfile::tempdir_in(volume).unwrap())
}

impl Volume {
    fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Read-only files would stay on the volume.
impl Drop for Volume {
    #[allow(clippy::permissions_set_readonly_false)]
    fn drop(&mut self) {
        for entry in walkdir::WalkDir::new(self.path()).into_iter().flatten() {
            let mut permissions = entry.metadata().unwrap().permissions();
            permissions.set_readonly(false);
            let _ = fs::set_permissions(entry.path(), permissions);
        }
    }
}

/// It identifies a file by its entry in its folder, which changes with its name.
#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_EXFAT, a folder on an exFAT volume"]
fn native_undone_copies_leave_nothing_behind() {
    let (root, target) = (tempfile::tempdir().unwrap(), volume());
    let (folder, file) = (root.path().join("folder"), root.path().join("file"));
    fs::create_dir_all(folder.join("sub")).unwrap();
    for name in ["a", "b", "sub/c"] {
        fs::write(folder.join(name), name).unwrap();
        protect(&folder.join(name));
    }
    fs::write(&file, b"file").unwrap();
    let sources = vec![folder.clone(), file];
    let transfer = Transfer::run(FileOpType::Copy, sources, target.path()).completed();
    for _ in 0..2 {
        assert!(read_only(&target.path().join("folder/sub/c")));
        assert_eq!(fs::read(target.path().join("file")).unwrap(), b"file");
        transfer.undo();
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        transfer.redo();
    }
    // One changed since stops Undo, which puts back what it had set aside.
    fs::write(target.path().join("file"), b"else").unwrap();
    let history = &transfer.history;
    let refused = transfer
        .runtime
        .block_on(crate::commands::ops::undo_last_action(history));
    refused.unwrap_err();
    let entries = fs::read_dir(target.path()).unwrap();
    let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["file", "folder"]);
    assert_eq!(fs::read(target.path().join("folder/a")).unwrap(), b"a");
}

#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_EXFAT, a folder on an exFAT volume"]
fn native_a_read_only_file_is_replaced_once_the_user_agreed() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let (root, target) = (tempfile::tempdir().unwrap(), volume());
        let (source, place) = (root.path().join("notes"), target.path().join("notes"));
        fs::write(&source, b"new").unwrap();
        fs::write(&place, b"old").unwrap();
        protect(&place);
        let agreed = replace(&[&source]);
        Transfer::replacing(kind, vec![source.clone()], target.path(), agreed).completed();
        assert_eq!(fs::read(&place).unwrap(), b"new");
        assert!(!read_only(&place));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
    }
}
