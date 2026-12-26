//! What the engine does with the photos of an iPhone GVfs mounted. Only reads the phone.
use super::*;
use std::path::Path;
use std::time::{Duration, Instant};

fn copy(source: &Path, target: &Path, stop_after: Option<Duration>) -> (OpStatus, Duration) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let operation = FileOperation::new(
        FileOpType::Copy,
        vec![source.into()],
        Some(target.into()),
        None,
    );
    let cancel = operation.cancel_flag.clone();
    let operation = Arc::new(Mutex::new(operation));
    let started = Instant::now();
    // Ends with the copy, when that comes first.
    let (copying, copied) = std::sync::mpsc::channel::<()>();
    let asked = std::thread::spawn(move || {
        let ended = copied.recv_timeout(stop_after?);
        if ended != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            return None;
        }
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        Some(Instant::now())
    });
    let shown = operation.clone();
    let watched = std::thread::spawn(move || {
        let mut last = (0, Instant::now());
        let mut longest = Duration::ZERO;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let operation = shown.lock().unwrap();
            if !matches!(
                operation.status,
                OpStatus::Queued | OpStatus::Running | OpStatus::Calculating
            ) {
                return longest;
            }
            if operation.processed_bytes != last.0 {
                last = (operation.processed_bytes, Instant::now());
            }
            longest = longest.max(last.1.elapsed());
        }
    });
    runtime.block_on(FileOperationManager::execute_operation(
        Arc::new(HistoryManager::new()),
        operation.clone(),
    ));
    let ended = Instant::now();
    drop(copying);
    let status = operation.lock().unwrap().status.clone();
    let after = asked.join().unwrap();
    println!(
        "{source:?}: {status:?} in {:?}, longest without progress {:?}, stopped {:?} after asked",
        ended - started,
        watched.join().unwrap(),
        after.map(|asked| ended.saturating_duration_since(asked)),
    );
    println!("not given: {:?}", operation.lock().unwrap().left_out);
    (status, ended - started)
}

/// `OXYDE_IPHONE_ITEM="$XDG_RUNTIME_DIR/gvfs/gphoto2:host=Apple…/202611__" cargo test
/// -p oxyde-fs --lib iphone_photos -- --ignored --nocapture`; `OXYDE_IPHONE_STOP`, in seconds,
/// cancels the copy.
#[test]
#[ignore = "needs an iPhone plugged in, whose photos it copies to a temporary folder"]
fn the_photos_of_an_iphone_are_copied() {
    let source = PathBuf::from(std::env::var("OXYDE_IPHONE_ITEM").expect("OXYDE_IPHONE_ITEM"));
    let stop = std::env::var("OXYDE_IPHONE_STOP").ok();
    let stop = stop.map(|seconds| Duration::from_secs_f64(seconds.parse().unwrap()));
    let target = tempfile::tempdir_in(dirs::cache_dir().unwrap()).unwrap();
    copy(&source, target.path(), stop);
    for entry in walkdir::WalkDir::new(target.path()).into_iter().flatten() {
        let size = entry.metadata().unwrap().len();
        println!("left: {:?} {size}", entry.path().file_name().unwrap());
    }
}

/// `OXYDE_IPHONE_ITEM` is one of its photos here, asked for under the name it has with the
/// other setting of the phone.
#[test]
#[ignore = "needs an iPhone plugged in, which it mounts again and whose photo it copies"]
fn a_retry_mounts_an_iphone_again() {
    let photo = PathBuf::from(std::env::var("OXYDE_IPHONE_ITEM").expect("OXYDE_IPHONE_ITEM"));
    let other = &crate::utils::device_media::renamed_photo(photo.to_str().unwrap())[0];
    let root = crate::platform::platform().device_root(&photo).unwrap();
    let unmounted = std::process::Command::new("gio")
        .args(["mount", "-u"])
        .arg(&root)
        .status()
        .unwrap();
    assert!(unmounted.success() && !root.exists());
    let target = tempfile::tempdir_in(dirs::cache_dir().unwrap()).unwrap();
    let mut retry = FileOperation::new(
        FileOpType::Copy,
        vec![other.into()],
        Some(target.path().into()),
        None,
    );
    retry.folders.insert(other.into(), "202611__".into());
    let retry = Arc::new(Mutex::new(retry));
    let started = Instant::now();
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(FileOperationManager::execute_operation(
            Arc::new(HistoryManager::new()),
            retry.clone(),
        ));
    println!(
        "{:?} in {:?}",
        retry.lock().unwrap().status,
        started.elapsed()
    );
    let copied = target
        .path()
        .join("202611__")
        .join(photo.file_name().unwrap());
    assert_eq!(
        std::fs::read(copied).unwrap(),
        std::fs::read(photo).unwrap()
    );
}
