//! Single-use client of Oxyde's production library. Built outside the Cargo
//! targets by release_probe.py, beside private copies of the release workers.
#[cfg(facade)]
use oxyde_lib as app;
#[cfg(not(facade))]
mod app {
    #[cfg(target_os = "linux")]
    pub use oxyde_platform_linux as native;
    #[cfg(windows)]
    pub use oxyde_platform_windows as native;

    pub use native::platform;
    pub use oxyde_platform_api::app_paths;
    pub mod commands {
        pub use oxyde_search::commands::search;
    }
    pub mod systems {
        pub use oxyde_archive::systems::archive_operations;
        pub use oxyde_fs::systems::file_ops;
    }
    pub mod utils {
        pub use super::native::preview_protocol;
    }
}
use app::{
    commands::search::{advanced_search, AdvancedSearchOptions, QuickSearchEvent},
    platform::platform,
    systems::file_ops::{FileOpType, FileOperation, FileOperationManager},
    utils::preview_protocol::{self, Reply},
};
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::{Duration, Instant};

// Linux previews normally launch current_exe(). Use the same native launcher
// with an explicit path to the shipped executable, never this benchmark client.
#[cfg(target_os = "linux")]
use app::app_paths;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod linux_library;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod linux_sandbox;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod linux_worker;

#[cfg(target_os = "linux")]
fn preview(mode: &str, path: &Path) -> Vec<u8> {
    let exe = std::env::current_exe().unwrap().with_file_name("oxyde");
    let mut worker = linux_worker::Worker::start(&exe, mode, Some(path), 512 << 20).unwrap();
    worker
        .read_to_end(
            preview_protocol::MAX_REPLY,
            Instant::now() + Duration::from_secs(15),
        )
        .unwrap()
}

#[cfg(windows)]
fn preview(mode: &str, path: &Path) -> Vec<u8> {
    use app::platform::worker_test_support::preview as transport;
    let exe = std::env::current_exe()
        .unwrap()
        .with_file_name("oxyde-image-worker.exe");
    let timeout = Duration::from_secs(15);
    match mode {
        "image" => transport::run_image_in(&exe, path, timeout),
        "office-text" => transport::run_office_text_in(&exe, path, timeout),
        _ => unreachable!(),
    }
    .unwrap()
}

fn search(source: &Path) {
    let events = advanced_search(
        source.to_str().unwrap().to_string(),
        AdvancedSearchOptions {
            content: "oxyde-needle".into(),
            ..Default::default()
        },
        10_001,
        true,
        true,
        Arc::new(AtomicBool::new(false)),
    );
    let mut found = vec![];
    loop {
        match events.recv_timeout(Duration::from_secs(120)).unwrap() {
            QuickSearchEvent::Batch(batch) => found.extend(batch.into_iter().map(|item| item.name)),
            QuickSearchEvent::Finished { limited: false } => break,
            QuickSearchEvent::Failed(error) => panic!("search: {error}"),
            _ => panic!("incomplete search"),
        }
    }
    found.sort();
    let expected: Vec<_> = (0..10_000)
        .step_by(100)
        .map(|i| format!("{i:05}.txt"))
        .collect();
    assert_eq!(found, expected);
}

// A fresh client per sample gives each high-water mark a fresh lifetime.
#[cfg(target_os = "linux")]
mod memory {
    pub fn start() -> impl FnOnce() -> (usize, usize) {
        fn peak(who: libc::c_int) -> usize {
            // SAFETY: getrusage writes a complete rusage on success.
            unsafe {
                let mut value = std::mem::MaybeUninit::uninit();
                assert_eq!(libc::getrusage(who, value.as_mut_ptr()), 0);
                value.assume_init().ru_maxrss as usize * 1024
            }
        }
        || {
            // RUSAGE_SELF also counts Python's RSS inherited before exec.
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            let kib: usize = status
                .lines()
                .find_map(|line| line.strip_prefix("VmHWM:"))
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap();
            (kib * 1024, peak(libc::RUSAGE_CHILDREN))
        }
    }
}

#[cfg(windows)]
mod memory {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};

    pub fn start() -> impl FnOnce() -> (usize, usize) {
        // SAFETY: an unnamed accounting job with no limits. The worker's own
        // LPAC job remains nested and is managed by the production launcher.
        let job = unsafe {
            let raw = CreateJobObjectW(None, None).unwrap();
            let job = OwnedHandle::from_raw_handle(raw.0);
            AssignProcessToJobObject(raw, GetCurrentProcess()).unwrap();
            job
        };
        move || {
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            // SAFETY: the handle is live and the buffer matches the information class.
            unsafe {
                QueryInformationJobObject(
                    Some(HANDLE(job.as_raw_handle())),
                    JobObjectExtendedLimitInformation,
                    (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&info) as u32,
                    None,
                )
                .unwrap();
            }
            (info.PeakJobMemoryUsed, info.PeakProcessMemoryUsed)
        }
    }
}

fn main() {
    // The reference (88d9c79f) resolves both services at compile time.
    #[cfg(not(facade))]
    {
        app::platform::install();
        app::systems::archive_operations::install();
    }
    app::app_paths::initialize().unwrap();
    assert!(app::app_paths::is_portable());
    let args: Vec<_> = std::env::args_os().collect();
    let scenario = args[1].to_str().unwrap();
    let input = Path::new(&args[2]);
    let output = Path::new(&args[3]);
    let peak = memory::start();
    let started = Instant::now();
    match scenario {
        "list" => {
            #[cfg(facade)]
            let entries = platform().list_archive_directory(input, "", &|| Ok(()));
            #[cfg(not(facade))]
            let entries = platform().list_archive_directory(input, None, "", &|| Ok(()));
            let entries = entries.unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].name, "sample.txt");
            assert!(!entries[0].is_dir);
            assert_eq!(entries[0].size, 5);
        }
        "image" => {
            let bytes = preview("image", input);
            let Reply::Images {
                frames,
                limited: false,
                ..
            } = preview_protocol::decode(&bytes).unwrap()
            else {
                panic!("invalid image")
            };
            assert_eq!(frames.len(), 1);
            assert_eq!(frames[0].buffer().dimensions(), (2, 1));
            assert_eq!(
                frames[0].buffer().as_raw(),
                &[33, 22, 11, 255, 33, 22, 11, 255]
            );
        }
        "office" => {
            let bytes = preview("office-text", input);
            let Reply::Text(text) = preview_protocol::decode(&bytes).unwrap() else {
                panic!("invalid document")
            };
            assert_eq!(text, "oxyde-needle");
        }
        "search" => search(input),
        "copy-small" | "copy-large" | "compress" | "extract" => {
            let kind = match scenario {
                "compress" => FileOpType::Compress,
                "extract" => FileOpType::Extract,
                _ => FileOpType::Copy,
            };
            let sources = vec![input.to_owned()];
            let destination = Some(output.to_owned());
            let operation = Arc::new(Mutex::new(FileOperation::new(
                kind.clone(),
                sources.clone(),
                destination.clone(),
                None,
            )));
            match kind {
                FileOpType::Copy => FileOperationManager::perform_copy(
                    &operation,
                    sources,
                    destination,
                    false,
                    None,
                ),
                FileOpType::Compress => {
                    FileOperationManager::perform_compress(&operation, sources, destination)
                }
                FileOpType::Extract => {
                    FileOperationManager::perform_extract(&operation, sources, destination)
                }
                _ => unreachable!(),
            }
            .unwrap();
        }
        _ => panic!("unknown scenario"),
    }
    let elapsed = started.elapsed().as_nanos();
    let (first, second) = peak();
    println!("{elapsed} {first} {second}");
}
