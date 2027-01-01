//! Moves between volumes, whose sources go once their copies are flushed: what a wait for
//! the user leaves, and what comes back when the copy or its source left meanwhile.
use super::*;

/// Files that wait together for their removal, with a target on another volume.
struct Files {
    root: tempfile::TempDir,
    target: tempfile::TempDir,
}

impl Files {
    const NAMES: [&'static str; 5] = ["a", "b", "c", "d", "e"];

    fn new(target: tempfile::TempDir) -> Self {
        let root = tempfile::tempdir().unwrap();
        for name in Self::NAMES {
            fs::write(root.path().join(name), format!("content of {name}")).unwrap();
        }
        Self { root, target }
    }

    fn operation(&self) -> FileOperation {
        let sources = Self::NAMES.map(|name| self.root.path().join(name)).into();
        let target = Some(self.target.path().into());
        FileOperation::new(FileOpType::Move, sources, target, None)
    }

    /// The names of the sources, then of the copies, each with its own content.
    #[cfg(unix)]
    fn places(&self) -> [String; 2] {
        [&self.root, &self.target].map(|folder| {
            let files = content(folder.path()).into_iter();
            files
                .map(|(path, content)| {
                    let name = path.to_string_lossy().into_owned();
                    let expected = format!("content of {name}").into_bytes();
                    assert_eq!(content, Some(expected), "{name}");
                    name
                })
                .collect()
        })
    }
}

/// A folder holding `b` and a junction of Windows that nobody may remove, moved where a folder
/// of that name is, with a junction of that name too or not.
#[cfg(windows)]
#[test]
fn a_hidden_link_that_may_not_leave_is_asked_about() {
    for taken in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let (folder, target) = (root.path().join("folder"), root.path().join("target"));
        fs::create_dir(&folder).unwrap();
        fs::create_dir_all(target.join("folder")).unwrap();
        fs::write(folder.join("b"), "b").unwrap();
        let links = [folder.join("My Music"), target.join("folder/My Music")];
        for link in &links[..1 + usize::from(taken)] {
            hidden_junction(link, root.path());
        }
        rights(&links[0], &["/deny", "*S-1-1-0:(DE)"]);
        rights(&folder, &["/deny", "*S-1-1-0:(DC)"]);
        let answers = HashMap::from([(
            folder.to_string_lossy().into_owned(),
            crate::models::ConflictAction::Replace,
        )]);
        let operation = FileOperation::new(
            FileOpType::Move,
            vec![folder.clone()],
            Some(target.clone()),
            Some(answers),
        );
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        rights(&links[0], &["/remove:d", "*S-1-1-0"]);
        rights(&folder, &["/remove:d", "*S-1-1-0"]);
        assert_eq!(run.asked.len(), 1);
        assert_eq!(run.left().names, [r"folder\My Music"]);
        assert!(links[0].symlink_metadata().is_ok());
        assert_eq!(fs::read(target.join("folder/b")).unwrap(), b"b");
        assert_eq!(links[1].symlink_metadata().is_ok(), taken);
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::models::error::{MOVED_COPY_GONE, MOVED_SOURCE_CHANGED};

    /// Moves `files`, `meanwhile` acting on their folder while the last one is being copied.
    fn run_meanwhile(
        files: &Files,
        meanwhile: impl FnOnce(&Path) + Send + 'static,
        answer: impl FnMut(&FailedItem) -> Option<FailureAnswer>,
    ) -> Run {
        let operation = files.operation();
        let last = files.root.path().join("e");
        let hold = crate::systems::file_ops::item_outcomes::hold_copy(&operation.id, &last);
        let folder = files.root.path().to_path_buf();
        let acting = std::thread::spawn(move || {
            hold.wait_arrival();
            meanwhile(&folder);
            hold.release();
        });
        let run = run(operation, answer);
        acting.join().unwrap();
        run
    }

    /// The folder of `files` refuses the removals once the last one is being copied.
    fn run_refused(files: &Files, answer: impl FnMut(&FailedItem) -> Option<FailureAnswer>) -> Run {
        let run = run_meanwhile(files, |folder| set_mode(folder, 0o555), answer);
        set_mode(files.root.path(), 0o755);
        run
    }

    #[test]
    fn a_source_changed_after_its_copy_stays_without_another_try() {
        let Some(target) = elsewhere() else {
            return;
        };
        let files = Files::new(target);
        let change = |folder: &Path| {
            use std::io::Write;
            let mut log = fs::File::options()
                .append(true)
                .open(folder.join("a"))
                .unwrap();
            log.write_all(b", then more").unwrap();
            // Saved as many editors do.
            fs::write(folder.join("new"), "content of another b").unwrap();
            fs::rename(folder.join("new"), folder.join("b")).unwrap();
        };
        let run = run_meanwhile(&files, change, |_| Some(FailureAnswer::Skip));
        assert_eq!(run.names(), ["a", "b"]);
        for item in &run.asked {
            assert_eq!((item.step, item.others), (FailedStep::Removal, true));
            assert!(!item.retry);
            assert_eq!(item.cause, MOVED_SOURCE_CHANGED);
        }
        let text = |folder: &tempfile::TempDir, name| {
            fs::read_to_string(folder.path().join(name)).unwrap()
        };
        let sources = content(files.root.path());
        assert_eq!(sources.len(), 2);
        assert_eq!(text(&files.root, "a"), "content of a, then more");
        assert_eq!(text(&files.root, "b"), "content of another b");
        for name in Files::NAMES {
            assert_eq!(text(&files.target, name), format!("content of {name}"));
        }
        // Copied: the notice has nothing to try again.
        assert_eq!(run.left().names, ["a", "b"]);
        assert!(run.operation.left_out_retry().is_none());

        // The copies are all that is left of what was moved: they stay, until the user puts
        // the sources elsewhere.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let refused = runtime.block_on(crate::commands::ops::undo_last_action(&run.history));
        let last = crate::models::error::HistoryCopyIssue::OnlyCopy;
        assert!(matches!(
            refused,
            Err(crate::models::CommandError::HistoryCopy(failure)) if failure.issue == last
        ));
        assert_eq!(content(files.root.path()), sources);
        assert_eq!(content(files.target.path()).len(), 5);
        let elsewhere = tempfile::tempdir().unwrap();
        for name in ["a", "b"] {
            let source = files.root.path().join(name);
            fs::copy(&source, elsewhere.path().join(name)).unwrap();
            fs::remove_file(source).unwrap();
        }
        undo(&run);
        assert_eq!(files.places(), ["abcde", ""]);
        assert_eq!(content(elsewhere.path()), sources);
    }

    #[test]
    fn a_question_waits_for_no_source_already_copied() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let files = Files::new(target);
        let refused = Refused::file(&files.root.path().join("e"));
        let mut left = Vec::new();
        let run = run(files.operation(), |_| {
            left = fs::read_dir(files.root.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            Some(FailureAnswer::Skip)
        });
        assert_eq!(run.names(), ["e"]);
        assert_eq!(left, ["e"], "the others were moved before the question");
        drop(refused);
        assert_eq!(files.places(), ["e", "abcd"]);
    }

    #[test]
    fn a_source_whose_copy_was_deleted_meanwhile_stays() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let files = Files::new(target);
        let run = run_refused(&files, |item| {
            assert_eq!(item.step, FailedStep::Removal);
            let name = item.source.file_name().unwrap().to_str().unwrap();
            if name == "a" {
                for name in ["a", "b"] {
                    fs::remove_file(files.target.path().join(name)).unwrap();
                }
                set_mode(files.root.path(), 0o755);
            }
            Some(if ["b", "d"].contains(&name) {
                FailureAnswer::Skip
            } else {
                FailureAnswer::Retry
            })
        });
        assert_eq!(run.names(), Files::NAMES);
        assert_eq!(files.places(), ["abd", "cde"]);
        let left = run.left();
        assert_eq!(left.failed, 3);
        assert!(left.first.contains(MOVED_COPY_GONE), "{}", left.first);

        // Undo and Redo bring what was moved, and the copy left beside its source.
        undo(&run);
        assert_eq!(files.places(), ["abcde", ""]);
        redo(&run);
        assert_eq!(files.places(), ["abd", "cde"]);
        undo(&run);
        assert_eq!(files.places(), ["abcde", ""]);
        redo(&run);

        // The notice's Retry takes those that have no copy.
        let retry = super::run(run.operation.left_out_retry().unwrap(), |_| None);
        assert_eq!(retry.operation.status, OpStatus::Completed);
        assert_eq!(files.places(), ["d", "abcde"]);
    }

    #[test]
    fn cancelling_removes_no_source_whose_copy_was_deleted_meanwhile() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let files = Files::new(target);
        let run = run_refused(&files, |_| {
            for name in Files::NAMES {
                fs::remove_file(files.target.path().join(name)).unwrap();
            }
            set_mode(files.root.path(), 0o755);
            None
        });
        assert_eq!(run.asked.len(), 1);
        assert_eq!(files.places(), ["abcde", ""]);
    }

    #[test]
    fn a_link_that_replaced_its_target_is_not_said_left_out_when_its_source_stays() {
        use crate::models::ConflictAction;
        // Between Btrfs subvolumes, the rename is refused before the volumes are compared.
        let Some(target) = on_volume(Path::new("/dev/shm")).filter(|_| !reads_all()) else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let links = ["over", "plain"].map(|name| root.path().join(name));
        for link in &links {
            std::os::unix::fs::symlink("somewhere", link).unwrap();
        }
        let replaced = target.path().join("over");
        fs::write(&replaced, "former").unwrap();
        let replace = [(
            links[0].to_string_lossy().into_owned(),
            ConflictAction::Replace,
        )];
        let operation = FileOperation::new(
            FileOpType::Move,
            links.to_vec(),
            Some(target.path().into()),
            Some(replace.into()),
        );
        set_mode(root.path(), 0o555);
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        set_mode(root.path(), 0o755);
        let mut steps: Vec<_> = run.asked.iter().map(|item| item.step).collect();
        steps.sort_by_key(|step| *step != FailedStep::Removal);
        // The one that replaced a file cannot be taken back; the other was.
        assert_eq!(steps, [FailedStep::Removal, FailedStep::Move]);
        assert_eq!(fs::read_link(&replaced).unwrap(), Path::new("somewhere"));
        assert!(!target.path().join("plain").is_symlink());
        assert!(links.iter().all(|link| link.is_symlink()));
        let history = run.history.get_state();
        let overwritten = history.undo_stack[0].details.overwritten_files.as_ref();
        assert_eq!(*overwritten.unwrap(), [replaced.to_string_lossy()]);
        // Undo stops there instead of reaching the action before.
        let block = history.undo_stack[0].undo_block();
        assert_eq!(
            block,
            Some(crate::models::transaction::UndoBlock::Overwrite)
        );
        assert_eq!(run.left().names, ["over", "plain"]);
        let retry = run.operation.left_out_retry().unwrap();
        assert_eq!(retry.sources, [links[1].clone()]);
    }

    /// Shows `folder` read-only at `at`. Only an administrator of a mount namespace can:
    /// `unshare --map-root-user --mount` runs this test as one.
    fn bind_read_only(folder: &Path, at: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let text = |path: &Path| std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let (folder, at) = (text(folder), text(at));
        let read_only = libc::MS_BIND | libc::MS_REMOUNT | libc::MS_RDONLY;
        [libc::MS_BIND, read_only].into_iter().all(|flags| {
            // SAFETY: two paths; no file system type nor data for a bind mount.
            let mounted = unsafe {
                libc::mount(
                    folder.as_ptr(),
                    at.as_ptr(),
                    std::ptr::null(),
                    flags,
                    std::ptr::null(),
                )
            };
            mounted == 0
        })
    }

    #[test]
    fn a_move_from_a_read_only_volume_stops_at_once() {
        let files = Files::new(tempfile::tempdir().unwrap());
        let mount = tempfile::tempdir().unwrap();
        if !bind_read_only(files.root.path(), mount.path()) {
            return;
        }
        let mut operation = files.operation();
        operation.sources = Files::NAMES.map(|name| mount.path().join(name)).into();
        let run = run(operation, |_| Some(FailureAnswer::Skip));
        // SAFETY: a path mounted above.
        unsafe {
            let at = std::ffi::CString::new(mount.path().to_str().unwrap()).unwrap();
            libc::umount2(at.as_ptr(), libc::MNT_DETACH);
        }
        assert_eq!(run.names(), [""; 0]);
        let status = &run.operation.status;
        assert!(
            matches!(status, OpStatus::Error(error) if error.contains("os error 30")),
            "{status:?}"
        );
        assert_eq!(files.places(), ["abcde", ""]);
    }

    #[test]
    fn undo_brings_back_a_copy_whose_source_was_deleted_since() {
        let Some(target) = elsewhere().filter(|_| !reads_all()) else {
            return;
        };
        let files = Files::new(target);
        let run = run_refused(&files, |_| Some(FailureAnswer::SkipAll));
        assert_eq!(files.places(), ["abcde", "abcde"]);
        fs::remove_file(files.root.path().join("b")).unwrap();
        for _ in 0..2 {
            undo(&run);
            assert_eq!(files.places(), ["abcde", ""]);
            redo(&run);
            assert_eq!(files.places(), ["abcde", "abcde"]);
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::process::{Child, Command, Stdio};

    /// A program copied to `path` and running: it can be read, not deleted.
    struct Running(Child);
    impl Running {
        fn at(path: &Path) -> Self {
            let system = std::env::var_os("SystemRoot").unwrap();
            fs::copy(Path::new(&system).join("System32/ping.exe"), path).unwrap();
            let child = Command::new(path)
                .args(["-n", "120", "127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn();
            Self(child.unwrap())
        }
    }
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn second_volume() -> tempfile::TempDir {
        let volume = std::env::var_os("OXYDE_TEST_SECOND_VOLUME");
        let volume = volume.expect("set OXYDE_TEST_SECOND_VOLUME to a writable second volume");
        let mut folder = tempfile::Builder::new();
        folder.prefix("oxyde-removals-").tempdir_in(volume).unwrap()
    }

    #[test]
    #[ignore = "requires OXYDE_TEST_SECOND_VOLUME, on another volume than the temporary folder"]
    fn native_cross_volume_running_program_stays_and_undo_and_redo_follow() {
        for deleted_since in [false, true] {
            let album = Album::new(second_volume());
            let tool = album.path("tools/tool.exe");
            fs::create_dir(tool.parent().unwrap()).unwrap();
            let running = Running::at(&tool);
            let before = content(&album.root.path().join("album"));
            let run = run(album.operation(FileOpType::Move), |_| {
                Some(FailureAnswer::Skip)
            });
            assert_eq!(run.names(), ["tool.exe"]);
            assert_eq!(run.asked[0].step, FailedStep::Removal);
            assert_eq!(run.left().failed, 1);
            // Copied whole, and only it stays with its folder.
            assert_eq!(content(&album.target.path().join("album")), before);
            assert_eq!(content(&album.root.path().join("album")).len(), 2);
            drop(running);
            if deleted_since {
                fs::remove_dir_all(album.root.path().join("album")).unwrap();
            }
            undo(&run);
            assert_eq!(content(&album.root.path().join("album")), before);
            assert!(content(album.target.path()).is_empty());
            redo(&run);
            assert_eq!(content(&album.target.path().join("album")), before);
            let kept = content(&album.root.path().join("album"));
            assert_eq!(kept.len(), 2, "{kept:?}");
            undo(&run);
            assert_eq!(content(&album.root.path().join("album")), before);
            assert!(content(album.target.path()).is_empty());
        }
    }

    #[test]
    #[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
    fn native_source_whose_copy_was_deleted_inside_wsl_meanwhile_stays() {
        let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
        let folder = format!(r"\\wsl.localhost\{distribution}\var\tmp");
        let files = Files::new(tempfile::tempdir_in(folder).unwrap());
        let inside = files.target.path().file_name().unwrap();
        let inside = format!("/var/tmp/{}/b", inside.to_str().unwrap());
        let mut running = Some(Running::at(&files.root.path().join("b")));
        let run = run(files.operation(), |_| {
            let deleted = Command::new("wsl.exe")
                .args(["-d", &distribution, "--exec", "rm", &inside])
                .status();
            assert!(deleted.unwrap().success());
            running = None;
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.names(), ["b"]);
        assert_eq!(run.left().failed, 1);
        let names = |folder: &Path| content(folder).into_keys().collect::<Vec<_>>();
        assert_eq!(names(files.root.path()), [Path::new("b")]);
        assert_eq!(
            names(files.target.path()),
            ["a", "c", "d", "e"].map(PathBuf::from)
        );
    }

    #[test]
    #[ignore = "requires OXYDE_TEST_SECOND_VOLUME, on another volume than the temporary folder"]
    fn native_cross_volume_retry_removes_the_program_once_closed() {
        let files = Files::new(second_volume());
        let tool = files.root.path().join("b");
        let mut running = Some(Running::at(&tool));
        let run = run(files.operation(), |_| {
            running = None;
            Some(FailureAnswer::Retry)
        });
        assert_eq!(run.names(), ["b"]);
        assert_eq!(run.operation.status, OpStatus::Completed);
        assert!(content(files.root.path()).is_empty());
        assert_eq!(content(files.target.path()).len(), 5);
    }
}
