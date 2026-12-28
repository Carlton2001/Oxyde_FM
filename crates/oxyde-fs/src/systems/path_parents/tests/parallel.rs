use super::*;
use crate::platform::windows_reparse_tests::junction;

fn tree(root: &Path, folders: usize) -> std::path::PathBuf {
    let selected = root.join("selected");
    for folder in 0..folders {
        let nested = selected.join(format!("f{folder:02}")).join("inner");
        std::fs::create_dir_all(&nested).unwrap();
        for file in 0..20 {
            std::fs::write(nested.join(format!("{file}.bin")), b"data").unwrap();
        }
    }
    std::fs::write(selected.join("top.bin"), b"top").unwrap();
    selected
}

#[test]
fn parallel_subfolders_are_removed_without_following_nested_junctions() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("witness"), b"outside witness").unwrap();
    let selected = tree(root.path(), 24);
    junction(&selected.join("f07").join("inner").join("link"), &outside);
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let checkpoint = || {
        calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    };
    remove(&selected, 4, &checkpoint, &|_, error| Err(error)).unwrap();
    assert!(!selected.exists());
    assert!(calls.into_inner() > 24 * 20);
    assert_eq!(
        std::fs::read(outside.join("witness")).unwrap(),
        b"outside witness"
    );
}

#[test]
fn the_rest_goes_without_the_files_in_use_and_the_folders_holding_them() {
    use std::os::windows::fs::OpenOptionsExt;
    for workers in [1, 4] {
        let root = tempfile::tempdir().unwrap();
        let selected = tree(root.path(), 24);
        let used = [
            selected.join("f03").join("inner").join("7.bin"),
            selected.join("top.bin"),
        ];
        let open: Vec<_> = used
            .iter()
            .map(|path| File::options().read(true).share_mode(1).open(path).unwrap())
            .collect();
        let refused = std::sync::Mutex::new(Vec::new());
        remove(&selected, workers, &|| Ok(()), &|path, error| {
            assert_eq!(error.raw_os_error(), Some(32));
            refused.lock().unwrap().push(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        let mut refused = refused.into_inner().unwrap();
        refused.sort();
        // Neither twice, nor the folders that stay because of them.
        assert_eq!(refused, used, "{workers}");
        drop(open);
        let mut left = Vec::new();
        for entry in std::fs::read_dir(&selected).unwrap() {
            left.push(entry.unwrap().file_name());
        }
        left.sort();
        assert_eq!(left, ["f03", "top.bin"], "{workers}");
        assert_eq!(std::fs::read(&used[0]).unwrap(), b"data");
        // Free again, they go.
        remove(&selected, workers, &|| Ok(()), &|_, error| Err(error)).unwrap();
        assert!(!selected.exists());
    }
}

#[test]
fn an_error_of_the_caller_ends_the_removal() {
    use std::os::windows::fs::OpenOptionsExt;
    for workers in [1, 4] {
        let root = tempfile::tempdir().unwrap();
        let selected = tree(root.path(), 24);
        let used = selected.join("f03").join("inner").join("7.bin");
        let _open = File::options()
            .read(true)
            .share_mode(1)
            .open(&used)
            .unwrap();
        let error = remove(&selected, workers, &|| Ok(()), &|_, error| Err(error)).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(32), "{workers}");
        assert!(used.exists());
    }
}

#[test]
fn cancellation_reaches_every_worker_and_releases_handles() {
    let root = tempfile::tempdir().unwrap();
    let selected = tree(root.path(), 24);
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let checkpoint = || {
        if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 40 {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        Ok(())
    };
    let error = remove(&selected, 4, &checkpoint, &|_, error| Err(error)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(selected.exists());
    // No handle is left open on the remaining tree.
    std::fs::rename(&selected, root.path().join("released")).unwrap();
}
