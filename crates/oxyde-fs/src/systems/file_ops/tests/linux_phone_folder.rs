//! What the engine does in a folder of a phone GVfs mounted, whose files take no date and
//! whose folders are read file by file.
use super::*;
use crate::commands::ops::{redo_last_action, undo_last_action};
use crate::models::ConflictAction;
use std::path::Path;

struct Phone {
    folder: PathBuf,
    history: Arc<HistoryManager>,
    runtime: tokio::runtime::Runtime,
}

impl Phone {
    /// As the interface after each operation. GVfs (1.62) keeps the old name of what it
    /// moved until then, and answers `EIO` for it.
    fn list(&self) {
        for folder in [self.folder.clone(), self.folder.join("docs")] {
            let _ = std::fs::read_dir(folder).map(Iterator::count);
        }
    }

    fn run(&self, kind: FileOpType, source: &Path, target: Option<&Path>, replace: bool) {
        let resolutions = replace.then(|| {
            let name = source.to_string_lossy().into_owned();
            std::collections::HashMap::from([(name, ConflictAction::Replace)])
        });
        let operation = FileOperation::new(
            kind.clone(),
            vec![source.into()],
            target.map(Path::to_path_buf),
            resolutions,
        );
        let operation = Arc::new(Mutex::new(operation));
        let started = std::time::Instant::now();
        self.runtime
            .block_on(FileOperationManager::execute_operation(
                self.history.clone(),
                operation.clone(),
            ));
        let status = operation.lock().unwrap().status.clone();
        println!("{kind:?} {source:?}: {status:?} in {:?}", started.elapsed());
        assert_eq!(status, OpStatus::Completed);
        self.list();
    }

    fn undo(&self) {
        let undone = self.runtime.block_on(undo_last_action(&self.history));
        println!("undo: {:?}", undone.as_ref().map(|_| ()));
        undone.unwrap();
        self.list();
    }

    fn redo(&self) {
        let redone = self.runtime.block_on(redo_last_action(&self.history));
        println!("redo: {:?}", redone.as_ref().map(|_| ()));
        redone.unwrap();
        self.list();
    }
}

impl Phone {
    fn new() -> Self {
        let parent = std::env::var("OXYDE_PHONE_FOLDER").expect("OXYDE_PHONE_FOLDER");
        let name = format!("oxyde-essai-{}", uuid::Uuid::new_v4().simple());
        let folder = Path::new(&parent).join(name);
        std::fs::create_dir(&folder).unwrap();
        Self {
            folder,
            history: Arc::new(HistoryManager::new()),
            runtime: tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap(),
        }
    }
}

/// GVfs gives a file the size it had before its writer closed it, and the kernel keeps it for
/// a second when the folder is listed meanwhile, by a tab or another program: the copy was
/// then read back as an empty file, and removed. Same command as below.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn files_go_to_a_phone_whose_folder_is_listed_meanwhile() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let phone = Phone::new();
    let root = tempfile::tempdir().unwrap();
    let many = root.path().join("many");
    std::fs::create_dir(&many).unwrap();
    for number in 1..=40usize {
        std::fs::write(many.join(format!("{number}.txt")), vec![b'a'; number * 90]).unwrap();
    }
    // Read back another way past 8 MiB.
    std::fs::write(many.join("large.bin"), vec![7; 10 << 20]).unwrap();

    let sent = phone.folder.join("many");
    let ended = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !ended.load(Ordering::Relaxed) {
                let _ = std::fs::read_dir(&sent).map(Iterator::count);
            }
        });
        let copied = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            phone.run(FileOpType::Copy, &many, Some(&phone.folder), false);
        }));
        ended.store(true, Ordering::Relaxed);
        copied.unwrap();
    });
    for entry in std::fs::read_dir(&many).unwrap().flatten() {
        let copy = std::fs::read(sent.join(entry.file_name())).unwrap();
        assert!(copy == std::fs::read(entry.path()).unwrap());
    }
    phone.run(FileOpType::Delete, &sent, None, false);
    std::fs::remove_dir(&phone.folder).unwrap();
}

/// Android refuses `:` in the name of a file and of the folders above it. Same command as below.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn files_take_on_a_phone_names_it_accepts() {
    let phone = Phone::new();
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("a : b");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("10:30 ?.txt"), b"inside").unwrap();
    let alone = root.path().join("10:30 ?.txt");
    std::fs::write(&alone, b"alone").unwrap();
    let (inside, beside) = (
        phone.folder.join("a _ b/10_30 _.txt"),
        phone.folder.join("10_30 _.txt"),
    );
    phone.run(FileOpType::Copy, &folder, Some(&phone.folder), false);
    phone.run(FileOpType::Copy, &alone, Some(&phone.folder), false);
    assert_eq!(std::fs::read(&inside).unwrap(), b"inside");
    assert_eq!(std::fs::read(&beside).unwrap(), b"alone");
    phone.undo();
    assert!(!beside.exists());
    phone.redo();
    assert_eq!(std::fs::read(&beside).unwrap(), b"alone");

    std::fs::write(&alone, b"changed").unwrap();
    let sources = [&folder, &alone].map(|path| path.to_string_lossy().into_owned());
    let target = phone.folder.to_string_lossy().into_owned();
    let conflicts = phone
        .runtime
        .block_on(crate::commands::ops::check_conflicts(
            sources.to_vec(),
            target,
        ))
        .unwrap();
    let names: Vec<_> = conflicts.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["a _ b", "10_30 _.txt", "10_30 _.txt"]);
    phone.run(FileOpType::Copy, &alone, Some(&phone.folder), true);
    assert_eq!(std::fs::read(&beside).unwrap(), b"changed");
    let (named, refused) = (phone.folder.join("a _ b"), phone.folder.join("a : b"));
    assert!(crate::systems::item_rename::rename(&named, &refused).is_err());
    assert!(named.exists());

    phone.run(FileOpType::Delete, &phone.folder, None, false);
    assert!(!phone.folder.exists());
}

/// In a folder of its own, in the one given: `OXYDE_PHONE_FOLDER="$XDG_RUNTIME_DIR/gvfs/\
/// mtp:host=…/…/Download" cargo test -p oxyde-fs --lib phone_folder -- --ignored --nocapture`.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn files_go_to_a_mounted_phone_and_come_back() {
    let phone = Phone::new();
    let root = tempfile::tempdir().unwrap();
    let docs = root.path().join("docs");
    let large: Vec<u8> = (0..20_000_000u32)
        .map(|byte| (byte * 7 / 3) as u8)
        .collect();
    std::fs::create_dir_all(docs.join("nested")).unwrap();
    std::fs::write(docs.join("note é.txt"), b"note").unwrap();
    std::fs::write(docs.join("empty"), b"").unwrap();
    std::fs::write(docs.join("nested/large.bin"), &large).unwrap();

    let sent = phone.folder.join("docs");
    phone.run(FileOpType::Copy, &docs, Some(&phone.folder), false);
    assert!(std::fs::read(sent.join("nested/large.bin")).unwrap() == large);
    phone.undo();
    assert!(!sent.exists());
    phone.redo();
    assert_eq!(std::fs::read(sent.join("note é.txt")).unwrap(), b"note");

    let back = root.path().join("back");
    std::fs::create_dir(&back).unwrap();
    phone.run(FileOpType::Copy, &sent, Some(&back), false);
    assert!(std::fs::read(back.join("docs/nested/large.bin")).unwrap() == large);
    phone.undo();
    assert!(!back.join("docs").exists());

    let note = root.path().join("note é.txt");
    std::fs::write(&note, b"another").unwrap();
    phone.run(FileOpType::Copy, &note, Some(&sent), true);
    assert_eq!(std::fs::read(sent.join("note é.txt")).unwrap(), b"another");

    phone.run(FileOpType::Move, &note, Some(&phone.folder), false);
    assert!(!note.exists());
    phone.undo();
    assert_eq!(std::fs::read(&note).unwrap(), b"another");

    // On the phone itself, then off it.
    let nested = sent.join("nested");
    phone.run(FileOpType::Move, &nested, Some(&phone.folder), false);
    assert!(!nested.exists());
    phone.undo();
    assert!(nested.join("large.bin").exists());
    phone.run(FileOpType::Move, &sent, Some(&back), false);
    assert!(!sent.exists());
    assert!(std::fs::read(back.join("docs/nested/large.bin")).unwrap() == large);

    phone.run(FileOpType::Copy, &docs, Some(&phone.folder), false);
    phone.run(FileOpType::Delete, &sent, None, false);
    assert!(!sent.exists());
    assert_eq!(std::fs::read_dir(&phone.folder).unwrap().count(), 0);
    std::fs::remove_dir(&phone.folder).unwrap();
}

/// GVfs only gives a new name since its version 1.58, and before took the file it could not
/// rename away from the name it replaced. Same command as above.
#[test]
#[ignore = "needs a phone plugged in, and writes to it"]
fn the_items_of_a_phone_take_another_name() {
    use crate::systems::item_rename::rename_captured_with_checkpoint;
    let phone = Phone::new();
    let at = |name: &str| phone.folder.join(name);
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("docs/inner")).unwrap();
    for (name, content) in [
        ("docs/inner/deep.txt", "deep"),
        ("a.txt", "first"),
        ("taken.txt", "taken"),
    ] {
        std::fs::write(root.path().join(name), content).unwrap();
    }
    for name in ["docs", "a.txt", "taken.txt"] {
        let source = root.path().join(name);
        phone.run(FileOpType::Copy, &source, Some(&phone.folder), false);
    }

    let rename = |from: &str, to: &str| {
        let renamed = rename_captured_with_checkpoint(&at(from), &at(to), None, &mut || Ok(()));
        println!("{from} -> {to}: {:?}", renamed.as_ref().map(|_| ()));
        phone.list();
        renamed
    };
    let read = |name: &str| std::fs::read(at(name)).unwrap();
    let refused = rename("a.txt", "taken.txt").unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        (read("a.txt"), read("taken.txt")),
        (b"first".into(), b"taken".into())
    );

    // And back twice, by the proof each rename leaves to the history.
    for (from, to, inside) in [
        ("a.txt", "b é.txt", ""),
        ("docs", "papers", "/inner/deep.txt"),
    ] {
        let proof = rename(from, to).unwrap().unwrap();
        let [old, new] = [from, to].map(|name| at(name).to_string_lossy().into_owned());
        crate::commands::io::record_captured_rename(&phone.history, &old, &new, proof);
        let (first, second) = (at(from), at(to));
        let named = |present: &Path, absent: &Path| {
            assert!(!absent.exists());
            assert!(Path::new(&format!("{}{inside}", present.display())).exists());
        };
        named(&second, &first);
        for _ in 0..2 {
            phone.undo();
            named(&first, &second);
            phone.redo();
            named(&second, &first);
        }
        phone.undo();
    }

    // Another folder and another name at once.
    rename("a.txt", "docs/inner/c.txt").unwrap();
    assert_eq!(read("docs/inner/c.txt"), b"first");
    let names = std::fs::read_dir(at("docs/inner")).unwrap();
    assert_eq!(names.count(), 2);

    phone.run(FileOpType::Delete, &phone.folder, None, false);
    assert!(!phone.folder.exists());
}
