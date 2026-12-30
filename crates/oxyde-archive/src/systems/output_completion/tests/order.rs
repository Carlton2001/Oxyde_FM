use super::*;
use std::io::Write;

const MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

struct Decoded {
    /// Dropped first: its open folders would keep the temporary one.
    tree: OwnedTree,
    _temp: tempfile::TempDir,
}
impl Decoded {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extracted");
        std::fs::create_dir(&root).unwrap();
        let tree = OwnedTree::new(&root, true).unwrap();
        Self { tree, _temp: temp }
    }
    fn path(&self, index: usize) -> PathBuf {
        self.tree.path().join(format!("{}/{index}", index % 3))
    }
    fn file(&mut self, index: usize) -> (PathBuf, File) {
        let path = self.path(index);
        let mut file = self.tree.create_file(&path).unwrap();
        file.write_all(format!("content {index}").as_bytes())
            .unwrap();
        (path, file)
    }
    /// A handle the system refuses to flush.
    fn unflushable(&mut self, index: usize) -> (PathBuf, File) {
        let (path, file) = self.file(index);
        drop(file);
        let file = File::open(&path).unwrap();
        (path, file)
    }
}
fn mark_of(path: &Path) -> io::Result<Vec<u8>> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::read(stream)
}
fn is_open(path: &Path) -> bool {
    // An output being written shares reads only.
    File::options().write(true).open(path).is_err()
}

#[test]
fn every_file_is_marked_and_closed_before_it_counts_whatever_turbo_does() {
    for turbo in [|_| true, |_| false, |index| index % 7 < 4] {
        let mut decoded = Decoded::new();
        let mut completion = Completion::new(Durability::Kept, Some(MARK.to_vec()));
        let count = std::cell::Cell::new(0);
        let paths: Vec<_> = (0..60).map(|index| decoded.path(index)).collect();
        let mut finished = || {
            // In the archive's order: the file that counts is the oldest one left.
            let path = &paths[count.get()];
            assert!(!is_open(path), "{path:?}");
            assert_eq!(mark_of(path).unwrap(), MARK);
            count.set(count.get() + 1);
        };
        for index in 0..60 {
            let (path, file) = decoded.file(index);
            completion
                .add(
                    &decoded.tree,
                    path,
                    file.into(),
                    (1, None),
                    turbo(index),
                    &mut finished,
                )
                .unwrap();
            assert!(completion.queue.len() <= WINDOW);
            assert_eq!(count.get() + completion.queue.len(), index + 1);
            assert!(turbo(index) || completion.queue.is_empty());
        }
        completion.finish(&decoded.tree, &mut finished).unwrap();
        assert_eq!(count.get(), 60);
        assert!(completion.helpers.threads.len() <= HELPERS);
        drop(completion);
        decoded.tree.check().unwrap();
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(
                std::fs::read(path).unwrap(),
                format!("content {index}").as_bytes()
            );
        }
    }
}

/// The failure one file after the other would have met: later files may be written
/// already, none counts.
#[test]
fn a_refused_flush_is_reported_in_order_and_stops_the_count() {
    for turbo in [false, true] {
        for provenance in [None, Some(MARK.to_vec())] {
            let mut decoded = Decoded::new();
            let mut completion = Completion::new(Durability::Kept, provenance);
            let mut count = 0;
            let mut result = Ok(());
            for index in 0..40 {
                let (path, file) = match index {
                    20 | 23 => decoded.unflushable(index),
                    _ => decoded.file(index),
                };
                result = completion.add(
                    &decoded.tree,
                    path,
                    file.into(),
                    (1, None),
                    turbo,
                    &mut || count += 1,
                );
                if result.is_err() {
                    break;
                }
            }
            let error = result
                .and_then(|()| completion.finish(&decoded.tree, &mut || count += 1))
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(count, 20);
            // Already the first error: what followed is not looked at.
            let error = completion.first_error(&decoded.tree, error, false, &mut || count += 1);
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(count, 20);
            drop(completion);
            let root = decoded.tree.path().to_path_buf();
            drop(decoded.tree);
            assert!(!root.exists(), "a file was still held");
        }
    }
}

#[test]
fn a_file_replaced_before_its_mark_is_refused_in_order() {
    let mut decoded = Decoded::new();
    let mut completion = Completion::new(Durability::Kept, Some(MARK.to_vec()));
    let mut count = 0;
    for index in 0..5 {
        let (path, file) = decoded.file(index);
        // The third one is handed over with the file of another path.
        let path = if index == 2 { decoded.path(0) } else { path };
        let added = completion.add(
            &decoded.tree,
            path,
            file.into(),
            (1, None),
            true,
            &mut || count += 1,
        );
        if added.is_err() {
            assert!(completion.refused);
            assert_eq!(count, 2);
            return;
        }
    }
    let error = completion
        .finish(&decoded.tree, &mut || count += 1)
        .unwrap_err();
    assert!(error.to_string().contains("output changed"), "{error}");
    assert_eq!(count, 2);
}

#[test]
fn an_earlier_file_still_pending_explains_a_later_failure_unless_stopped() {
    let later = || io::Error::other("corrupt member");
    for (failing, cancelled, stop, expected) in [
        (true, false, false, io::ErrorKind::PermissionDenied),
        (false, false, false, io::ErrorKind::Other),
        (true, true, false, io::ErrorKind::Other),
        (true, false, true, io::ErrorKind::TimedOut),
    ] {
        let mut decoded = Decoded::new();
        let mut completion = Completion::new(Durability::Kept, None);
        // Not told yet: queued as they are, without a look at their answers.
        for index in 0..3 {
            let (path, file) = if failing && index == 1 {
                decoded.unflushable(index)
            } else {
                decoded.file(index)
            };
            let file = Arc::new(file);
            assert!(completion.helpers.staffed(index + 1));
            let answer = completion
                .helpers
                .run(file.clone(), |file| Durability::Kept.settle(file))
                .unwrap();
            completion.queue.push_back(Pending {
                path,
                file,
                size: 0,
                content: None,
                step: Step::Settling(answer),
            });
        }
        let error = if stop {
            io::ErrorKind::TimedOut.into()
        } else {
            later()
        };
        let mut count = 0;
        let error = completion.first_error(&decoded.tree, error, cancelled, &mut || count += 1);
        assert_eq!(error.kind(), expected);
        let finished = match (cancelled || stop, failing) {
            (true, _) => 0,
            (false, true) => 1,
            (false, false) => 3,
        };
        assert_eq!(count, finished);
        drop(completion);
        let root = decoded.tree.path().to_path_buf();
        drop(decoded.tree);
        assert!(!root.exists(), "a file was still held");
    }
}

/// The system may have dropped what it could not write: only its content proves a file.
#[test]
fn a_file_whose_flush_failed_is_written_again_or_the_extraction_begins_again() {
    for (turbo, lost) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut decoded = Decoded::new();
        let mut completion = Completion::new(Durability::Kept, None);
        let (path, file) = decoded.unflushable(0);
        let content = Some(blake3::hash(b"content 0"));
        let mut count = 0;
        completion
            .add(
                &decoded.tree,
                path.clone(),
                file.into(),
                (9, content),
                turbo,
                &mut || count += 1,
            )
            .and_then(|()| completion.finish(&decoded.tree, &mut || count += 1))
            .unwrap_err();
        assert_eq!(completion.failed().unwrap().0, path);
        if lost {
            std::fs::write(&path, b"\0\0\0\0\0\0\0\0\0").unwrap();
        }
        let file = File::options().read(true).write(true).open(&path).unwrap();
        let date = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1 << 30);
        file.set_modified(date).unwrap();
        completion.failed.as_mut().unwrap().file = file.into();
        let stop = || Err(io::ErrorKind::Interrupted.into());
        let stopped = completion.again(&decoded.tree, &stop, &mut || count += 1);
        assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::Interrupted);
        let again = completion.again(&decoded.tree, &|| Ok(()), &mut || count += 1);
        if lost {
            assert!(FileOperation::begins_again(&again.unwrap_err()));
            assert_eq!(count, 0);
            continue;
        }
        again.unwrap();
        assert_eq!(count, 1);
        assert!(completion.failed().is_none());
        assert_eq!(std::fs::read(&path).unwrap(), b"content 0");
        assert_eq!(path.metadata().unwrap().modified().unwrap(), date);
    }
}

#[test]
fn names_alone_start_no_helper() {
    let mut decoded = Decoded::new();
    let mut completion = Completion::new(Durability::Metadata, None);
    let mut count = 0;
    for index in 0..4 {
        let (path, file) = decoded.file(index);
        completion
            .add(
                &decoded.tree,
                path,
                file.into(),
                (1, None),
                true,
                &mut || count += 1,
            )
            .unwrap();
    }
    assert_eq!(count, 4);
    assert!(completion.helpers.threads.is_empty());
}

/// Sizes are only told here: what waits is bounded in bytes, and a file too large for the
/// disk is finished alone.
#[test]
fn large_files_wait_together_within_a_bound_or_alone() {
    for (largest, size, alone) in [
        (WINDOW_BYTES, WINDOW_BYTES / 4, false),
        (WINDOW_BYTES, WINDOW_BYTES, false),
        (WINDOW_BYTES, WINDOW_BYTES + 1, true),
        (SLOW_DISK_ALONE - 1, SLOW_DISK_ALONE - 1, false),
        (SLOW_DISK_ALONE - 1, SLOW_DISK_ALONE, true),
    ] {
        let mut decoded = Decoded::new();
        let mut completion = Completion::new(Durability::Kept, Some(MARK.to_vec()));
        completion.largest = Some(largest);
        let mut count = 0;
        for index in 0..12 {
            // Small ones between: a file finished alone waits for them first.
            let size = if index % 3 == 2 { 1 } else { size };
            let (path, file) = decoded.file(index);
            completion
                .add(
                    &decoded.tree,
                    path,
                    file.into(),
                    (size, None),
                    true,
                    &mut || count += 1,
                )
                .unwrap();
            assert!(completion.waiting <= WINDOW_BYTES);
            let waiting: u64 = completion.queue.iter().map(|file| file.size).sum();
            assert_eq!(completion.waiting, waiting);
            if alone && size != 1 {
                assert!(completion.queue.is_empty());
            }
        }
        completion
            .finish(&decoded.tree, &mut || count += 1)
            .unwrap();
        assert_eq!((count, completion.waiting), (12, 0));
        for index in 0..12 {
            assert_eq!(mark_of(&decoded.path(index)).unwrap(), MARK);
        }
    }
}

#[test]
fn files_are_finished_without_helpers_when_the_system_refuses_them() {
    let mut decoded = Decoded::new();
    let mut completion = Completion::new(Durability::Kept, Some(MARK.to_vec()));
    completion.helpers.refused = true;
    let mut count = 0;
    for index in 0..4 {
        let (path, file) = decoded.file(index);
        completion
            .add(
                &decoded.tree,
                path,
                file.into(),
                (1, None),
                true,
                &mut || count += 1,
            )
            .unwrap();
        assert!(completion.queue.is_empty());
        assert_eq!(mark_of(&decoded.path(index)).unwrap(), MARK);
    }
    assert_eq!(count, 4);
}

#[test]
fn a_helper_that_panics_refuses_its_file_and_goes_on() {
    let mut helpers = Helpers::default();
    let file = Arc::new(tempfile::tempfile().unwrap());
    assert!(helpers.staffed(1));
    for _ in 0..3 {
        let answer = helpers.run::<()>(file.clone(), |_| panic!("helper"));
        assert!(answer.unwrap().recv().unwrap().is_err());
    }
    let answer = helpers.run(file, |_| Ok(7)).unwrap();
    assert_eq!(answer.recv().unwrap().unwrap(), 7);
}
