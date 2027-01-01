//! Links of every kind and read-only files in copies, moves, their Undo and their Redo.
use super::*;
use crate::platform::{platform, windows_reparse_tests::junction, LinkTarget};
use crate::systems::path_parents::HeldParents;
use std::fs;
use std::path::Path;

#[path = "windows_links/exfat.rs"]
mod exfat;
#[path = "windows_links/quiet.rs"]
mod quiet;
#[path = "windows_links/served.rs"]
mod served;
#[path = "windows_links/twins.rs"]
mod twins;

const DIRECTORY: u32 = 0x10;
const HIDDEN_SYSTEM: u32 = 0x2 | 0x4;

fn read(link: &Path) -> LinkTarget {
    let parents = HeldParents::new(link).unwrap();
    let file = platform()
        .track_source_item(parents.directory(), link)
        .unwrap();
    let metadata = file.metadata().unwrap();
    platform()
        .source_link_target(&file, &metadata)
        .unwrap_or_else(|| panic!("{link:?} is no link"))
        .unwrap()
}

fn write(link: &Path, target: &LinkTarget) {
    let parents = HeldParents::new(link).unwrap();
    platform()
        .create_link(parents.directory(), link, target, false)
        .unwrap();
}

/// A hidden system junction, as `My Music` in Documents.
fn compatibility_link(link: &Path, junction: &Path) {
    let data = read(junction).data().to_vec();
    write(link, &LinkTarget::new(data, DIRECTORY | HIDDEN_SYSTEM));
}

/// Keeps everybody from listing it, as Windows does.
fn close(link: &Path) {
    let mut icacls = std::process::Command::new("icacls");
    icacls.arg(link).args(["/deny", "*S-1-1-0:(RD)", "/L"]);
    assert!(icacls.output().unwrap().status.success());
    assert!(closed(link));
}

fn closed(link: &Path) -> bool {
    fs::read_dir(link).is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
}

/// A folder for one test. Its links go first: `TempDir` stays on one closed to listing.
struct Root(tempfile::TempDir);

impl Root {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        fn remove_links(folder: &Path) {
            for item in fs::read_dir(folder).into_iter().flatten().flatten() {
                match item.file_type() {
                    // The link, never what it leads to.
                    Ok(kind) if kind.is_symlink() => drop(fs::remove_dir(item.path())),
                    Ok(kind) if kind.is_dir() => remove_links(&item.path()),
                    _ => {}
                }
            }
        }
        remove_links(self.path());
    }
}

/// `folder`, which holds a file, each kind of link this account can create, one to the folder
/// itself and a compatibility one; and `outside`, where they lead.
struct Fixture {
    root: Root,
    links: Vec<(&'static str, LinkTarget)>,
}

impl Fixture {
    fn new() -> Self {
        let root = Root::new();
        let (folder, outside) = (root.path().join("folder"), root.path().join("outside"));
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(folder.join("data.txt"), b"data").unwrap();
        fs::write(outside.join("witness"), b"outside").unwrap();
        junction(&folder.join("junction"), &outside);
        junction(&folder.join("sub/loop"), &folder);
        let wsl = b"\x1d\0\0\xa0\x08\0\0\0\x02\0\0\0/etc".to_vec();
        write(&folder.join("wsl"), &LinkTarget::new(wsl, 0));
        let mut names = vec!["junction", "sub/loop", "wsl"];
        // For administrators and the developer mode.
        use std::os::windows::fs::{symlink_dir, symlink_file};
        if symlink_file("data.txt", folder.join("to-file")).is_ok() {
            symlink_dir(&outside, folder.join("to-folder")).unwrap();
            symlink_file("missing", folder.join("broken")).unwrap();
            names.extend(["to-file", "to-folder", "broken"]);
        }
        compatibility_link(&folder.join("My Music"), &folder.join("junction"));
        close(&folder.join("My Music"));
        let links = names
            .into_iter()
            .map(|name| (name, read(&folder.join(name))))
            .collect();
        Self { root, links }
    }

    fn folder(&self) -> PathBuf {
        self.root.path().join("folder")
    }

    fn target(&self) -> PathBuf {
        let target = self.root.path().join("target");
        fs::create_dir_all(&target).unwrap();
        target
    }

    fn holds(&self, folder: &Path, compatibility: bool) {
        assert_eq!(fs::read(folder.join("data.txt")).unwrap(), b"data");
        for (name, link) in &self.links {
            assert_eq!(read(&folder.join(name)), *link, "{name}");
        }
        let music = folder.join("My Music");
        assert_eq!(music.symlink_metadata().is_ok(), compatibility);
        if compatibility {
            assert!(read(&music).is_compatibility() && closed(&music));
        }
        self.outside_is_untouched();
    }

    fn outside_is_untouched(&self) {
        let outside = self.root.path().join("outside");
        assert_eq!(fs::read(outside.join("witness")).unwrap(), b"outside");
        assert_eq!(fs::read_dir(outside).unwrap().count(), 1);
    }
}

fn gone(path: &Path) -> bool {
    path.symlink_metadata().is_err()
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

struct Transfer {
    history: Arc<HistoryManager>,
    runtime: tokio::runtime::Runtime,
    operation: Arc<Mutex<FileOperation>>,
}

impl Transfer {
    fn run(kind: FileOpType, sources: Vec<PathBuf>, target: &Path) -> Self {
        Self::replacing(kind, sources, target, None)
    }

    fn replacing(
        kind: FileOpType,
        sources: Vec<PathBuf>,
        target: &Path,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Self {
        let operation = FileOperation::new(kind, sources, Some(target.into()), resolutions);
        let transfer = Self {
            history: Arc::new(HistoryManager::new()),
            runtime: runtime(),
            operation: Arc::new(Mutex::new(operation)),
        };
        transfer
            .runtime
            .block_on(FileOperationManager::execute_operation(
                transfer.history.clone(),
                transfer.operation.clone(),
            ));
        transfer
    }

    fn completed(self) -> Self {
        assert_eq!(self.status(), OpStatus::Completed);
        self
    }

    fn status(&self) -> OpStatus {
        self.operation.lock().unwrap().status.clone()
    }

    fn undo(&self) {
        self.runtime
            .block_on(crate::commands::ops::undo_last_action(&self.history))
            .unwrap();
    }

    fn redo(&self) {
        self.runtime
            .block_on(crate::commands::ops::redo_last_action(&self.history))
            .unwrap();
    }
}

fn replace(sources: &[&Path]) -> Option<HashMap<String, ConflictAction>> {
    let answer = |path: &&Path| (path.to_string_lossy().into(), ConflictAction::Replace);
    Some(sources.iter().map(answer).collect())
}

#[::core::prelude::v1::test]
fn a_folder_is_copied_with_its_links_and_without_those_kept_for_old_programs() {
    let fixture = Fixture::new();
    let (folder, target) = (fixture.folder(), fixture.target());
    let copied = target.join("folder");
    let transfer = Transfer::run(FileOpType::Copy, vec![folder.clone()], &target).completed();
    fixture.holds(&copied, false);
    fixture.holds(&folder, true);
    {
        let operation = transfer.operation.lock().unwrap();
        assert_eq!(operation.total_files, 1 + fixture.links.len());
        assert_eq!(operation.processed_files, operation.total_files);
        assert_eq!(operation.item_states(), [ItemOutcome::Completed]);
    }
    transfer.undo();
    assert!(gone(&copied));
    fixture.holds(&folder, true);
    transfer.redo();
    fixture.holds(&copied, false);
    transfer.undo();
    assert!(gone(&copied));
    fixture.outside_is_untouched();
}

/// Moves the folder to `target`, where one of that name takes it item by item.
fn move_round_trip(fixture: &Fixture, target: &Path) {
    let folder = fixture.folder();
    let moved = target.join("folder");
    fs::create_dir(&moved).unwrap();
    let folders = replace(&[&folder]);
    let transfer = Transfer::replacing(FileOpType::Move, vec![folder.clone()], target, folders);
    let transfer = transfer.completed();
    assert!(gone(&folder));
    fixture.holds(&moved, true);
    let states = transfer.operation.lock().unwrap().item_states();
    assert_eq!(states, [ItemOutcome::Completed]);
    transfer.undo();
    fixture.holds(&folder, true);
    assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
    transfer.redo();
    assert!(gone(&folder));
    fixture.holds(&moved, true);
    transfer.undo();
    fixture.holds(&folder, true);
}

#[::core::prelude::v1::test]
fn moved_links_all_follow_undo_and_redo() {
    let fixture = Fixture::new();
    let target = fixture.target();
    move_round_trip(&fixture, &target);
}

#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_SECOND_VOLUME, on another volume than the temporary folder"]
fn links_moved_to_another_volume_are_recreated_then_removed() {
    let volume = std::env::var_os("OXYDE_TEST_SECOND_VOLUME");
    let volume = volume.expect("set OXYDE_TEST_SECOND_VOLUME to a writable second volume");
    let target = tempfile::tempdir_in(volume).unwrap();
    move_round_trip(&Fixture::new(), target.path());
}

#[::core::prelude::v1::test]
fn a_link_replaces_a_file_or_a_link_and_never_a_folder() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let fixture = Fixture::new();
        let (link, target) = (fixture.folder().join("junction"), fixture.target());
        let place = target.join("junction");
        let expected = read(&link);
        let transfer = |answers| {
            Transfer::replacing(kind.clone(), vec![link.clone()], &target, answers).status()
        };
        // Nobody answered: it stays.
        fs::write(&place, b"kept").unwrap();
        transfer(None);
        assert_eq!(fs::read(&place).unwrap(), b"kept");
        assert_eq!(read(&link), expected);

        fs::remove_file(&place).unwrap();
        fs::create_dir(&place).unwrap();
        fs::write(place.join("kept"), b"kept").unwrap();
        assert!(matches!(transfer(replace(&[&link])), OpStatus::Error(_)));
        assert_eq!(fs::read(place.join("kept")).unwrap(), b"kept");
        assert_eq!(read(&link), expected);

        fs::remove_dir_all(&place).unwrap();
        junction(&place, fixture.root.path());
        assert_eq!(transfer(replace(&[&link])), OpStatus::Completed);
        assert_eq!(read(&place), expected);
        assert_eq!(gone(&link), kind == FileOpType::Move);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        fixture.outside_is_untouched();
    }
}

fn read_only(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

fn protect(path: &Path) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).unwrap();
}

#[::core::prelude::v1::test]
fn a_read_only_file_is_replaced_once_the_user_agreed() {
    for kind in [FileOpType::Copy, FileOpType::Move] {
        let root = tempfile::tempdir().unwrap();
        let (source, target) = (root.path().join("notes.txt"), root.path().join("target"));
        fs::create_dir(&target).unwrap();
        fs::write(&source, b"new").unwrap();
        let old = target.join("notes.txt");
        let other = root.path().join("other");
        fs::write(&old, b"old").unwrap();
        fs::hard_link(&old, &other).unwrap();
        protect(&old);
        let answers = replace(&[&source]);
        Transfer::replacing(kind, vec![source], &target, answers).completed();
        assert_eq!(fs::read(&old).unwrap(), b"new");
        assert!(!read_only(&old));
        // Its other name keeps the content and the attribute.
        assert_eq!(fs::read(&other).unwrap(), b"old");
        assert!(read_only(&other));
    }
}

fn folder_attributes(path: &Path) -> u32 {
    use std::os::windows::fs::MetadataExt;
    fs::metadata(path).unwrap().file_attributes()
}

/// As `.git`, hidden, or a folder with an icon of its own, read-only.
#[::core::prelude::v1::test]
fn copied_folders_keep_their_attributes() {
    let root = tempfile::tempdir().unwrap();
    let (folder, target) = (root.path().join("folder"), root.path().join("target"));
    let hidden = folder.join("hidden");
    fs::create_dir_all(hidden.join("plain")).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(hidden.join("plain/data"), b"data").unwrap();
    oxyde_platform_windows::platform::platform()
        .set_fixture_file_attributes(&hidden, HIDDEN_SYSTEM)
        .unwrap();
    protect(&folder);
    let kept = [folder.as_path(), &hidden, &hidden.join("plain")].map(folder_attributes);
    let copied = target.join("folder");
    let whole = || {
        let hidden = copied.join("hidden");
        let copies = [copied.as_path(), &hidden, &hidden.join("plain")].map(folder_attributes);
        assert_eq!(copies, kept);
        assert_eq!(fs::read(hidden.join("plain/data")).unwrap(), b"data");
    };
    let transfer = Transfer::run(FileOpType::Copy, vec![folder.clone()], &target).completed();
    whole();
    transfer.undo();
    assert!(gone(&copied));
    transfer.redo();
    whole();
}

/// As the objects of a Git repository.
#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_SECOND_VOLUME, on another volume than the temporary folder"]
fn read_only_files_move_to_another_volume_and_back() {
    let volume = std::env::var_os("OXYDE_TEST_SECOND_VOLUME");
    let volume = volume.expect("set OXYDE_TEST_SECOND_VOLUME to a writable second volume");
    let target = tempfile::tempdir_in(volume).unwrap();
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("objects");
    let other = root.path().join("other");
    fs::create_dir_all(folder.join("sub")).unwrap();
    for name in ["a", "sub/b"] {
        fs::write(folder.join(name), name).unwrap();
        protect(&folder.join(name));
    }
    fs::hard_link(folder.join("a"), &other).unwrap();
    protect(&folder.join("sub"));
    let whole = |folder: &Path| {
        assert!(read_only(&folder.join("sub")));
        for name in ["a", "sub/b"] {
            assert_eq!(fs::read(folder.join(name)).unwrap(), name.as_bytes());
            assert!(read_only(&folder.join(name)), "{name}");
        }
        assert!(read_only(&other));
    };
    let moved = target.path().join("objects");
    let transfer = Transfer::run(FileOpType::Move, vec![folder.clone()], target.path()).completed();
    assert!(gone(&folder));
    whole(&moved);
    transfer.undo();
    assert!(gone(&moved));
    whole(&folder);
    transfer.redo();
    assert!(gone(&folder));
    whole(&moved);
}

/// Its share gives as creation date the older of the access and write dates.
#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn folders_go_to_wsl_and_back_with_undo_and_redo() {
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let wsl = tempfile::tempdir_in(format!(r"\\wsl.localhost\{distribution}\var\tmp")).unwrap();
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir_all(folder.join("sub")).unwrap();
    for name in ["a", "sub/b"] {
        fs::write(folder.join(name), name).unwrap();
    }
    let whole = |folder: &Path| {
        for name in ["a", "sub/b"] {
            // Read again: its access date changes.
            assert_eq!(fs::read(folder.join(name)).unwrap(), name.as_bytes());
        }
    };
    let there = wsl.path().join("folder");
    let copy = Transfer::run(FileOpType::Copy, vec![folder.clone()], wsl.path()).completed();
    whole(&there);
    copy.undo();
    assert!(gone(&there));
    copy.redo();
    whole(&there);
    fs::remove_dir_all(&folder).unwrap();
    let back = Transfer::run(FileOpType::Move, vec![there.clone()], root.path()).completed();
    whole(&folder);
    assert!(gone(&there));
    back.undo();
    whole(&there);
    assert!(gone(&folder));
}

/// WSL accepts to remove what its folder then keeps.
#[::core::prelude::v1::test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn an_undo_that_wsl_refuses_loses_nothing_and_says_so() {
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let wsl = tempfile::tempdir_in(format!(r"\\wsl.localhost\{distribution}\var\tmp")).unwrap();
    let allow = |mode: &str| {
        let name = wsl.path().file_name().unwrap().to_str().unwrap();
        let done = std::process::Command::new("wsl.exe")
            .args(["-d", &distribution, "--exec", "chmod", mode])
            .arg(format!("/var/tmp/{name}"))
            .status();
        assert!(done.unwrap().success());
    };
    let root = tempfile::tempdir().unwrap();
    let (file, folder) = (root.path().join("file"), root.path().join("folder"));
    fs::write(&file, b"content").unwrap();
    fs::create_dir(&folder).unwrap();
    let there = |path: &Path| wsl.path().join(path.file_name().unwrap());
    for (kind, source) in [(FileOpType::Move, &file), (FileOpType::Copy, &folder)] {
        let transfer = Transfer::run(kind.clone(), vec![source.clone()], wsl.path()).completed();
        allow("555");
        let refused = transfer
            .runtime
            .block_on(crate::commands::ops::undo_last_action(&transfer.history));
        allow("755");
        assert!(refused.is_err(), "{refused:?}");
        assert!(there(source).exists());
        assert_eq!(source.exists(), kind == FileOpType::Copy);
        transfer.undo();
        assert!(gone(&there(source)));
        assert!(source.exists());
    }
}
