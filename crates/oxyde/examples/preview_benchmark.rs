//! Times thumbnails and Shell icons through the production platform and workers, with
//! the admissions of the grid. Disk caches are neither read nor written, except by the
//! icon cache, kept in the `data` folder beside the executable.
//! Usage: preview_benchmark <images|pdf|video|icons> <folder> [limit] [rounds] [threads]

#[cfg(target_os = "windows")]
#[path = "../src/icon_session_worker.rs"]
mod icon_session_worker;
#[cfg(target_os = "windows")]
use oxyde_platform_windows::platform as native;

#[cfg(target_os = "windows")]
fn main() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    native::install();
    oxyde_ui::thumbnail_readers::install();
    // The icon and PDF sessions run this executable again.
    if icon_session_worker::run_if_requested() || oxyde_ui::preview_worker::run_if_requested() {
        return;
    }
    oxyde_platform_api::app_paths::initialize().expect("storage");
    let mut arguments = std::env::args().skip(1);
    let kind = arguments.next().expect("kind");
    let folder = arguments.next().expect("folder");
    let limit: usize = arguments.next().map_or(200, |value| value.parse().unwrap());
    let rounds: usize = arguments.next().map_or(1, |value| value.parse().unwrap());
    let threads = arguments.next().map(|value| value.parse().unwrap());
    let extensions: &[&str] = match kind.as_str() {
        "images" => &["jpg", "jpeg", "png", "webp", "gif", "bmp"],
        "pdf" => &["pdf"],
        "video" => &["mp4", "mkv", "mov"],
        "icons" => &["exe", "lnk", "ico"],
        _ => panic!("unknown kind"),
    };
    let mut files: Vec<_> = walkdir::WalkDir::new(folder)
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| extensions.contains(&value.to_ascii_lowercase().as_str()))
        })
        .collect();
    files.truncate(limit);
    let threads = threads.unwrap_or(if kind == "icons" { 2 } else { 4 });
    let platform = native::platform();
    for round in 0..rounds {
        let next = AtomicUsize::new(0);
        let failures = AtomicUsize::new(0);
        let done = Mutex::new(Vec::new());
        let started = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let text = path.to_string_lossy().into_owned();
                        let begun = Instant::now();
                        let result = match kind.as_str() {
                            "images" => platform
                                .run_preview_worker("image-thumbnail", path)
                                .map(|bytes| bytes.len())
                                .map_err(|error| error.to_string()),
                            "pdf" => platform
                                .pdf_grid_thumbnail(text)
                                .map(|image| image.len())
                                .map_err(|error| error.to_string()),
                            "video" => platform
                                .video_grid_thumbnail(text)
                                .map(|image| image.len())
                                .map_err(|error| error.to_string()),
                            _ => platform.file_icon(text, true).map(|image| image.len()),
                        };
                        if let Err(error) = result {
                            failures.fetch_add(1, Ordering::Relaxed);
                            eprintln!("{}: {error}", path.display());
                        }
                        done.lock()
                            .unwrap()
                            .push((started.elapsed(), begun.elapsed()));
                    }
                });
            }
        });
        let total = started.elapsed();
        let done = done.into_inner().unwrap();
        let mut latencies: Vec<Duration> = done.iter().map(|(_, latency)| *latency).collect();
        latencies.sort();
        let first = done.iter().map(|(at, _)| *at).min().unwrap_or_default();
        let at = |part: usize| latencies.get(latencies.len() * part / 100).copied();
        println!(
            "{kind} round={round} files={} failed={} total={total:.2?} first={first:.0?} \
             per_file={:.1?} p50={:.0?} p95={:.0?} max={:.0?}",
            files.len(),
            failures.load(Ordering::Relaxed),
            total / files.len().max(1) as u32,
            at(50).unwrap_or_default(),
            at(95).unwrap_or_default(),
            latencies.last().copied().unwrap_or_default(),
        );
        platform.purge_icon_cache();
    }
    let _ = platform.finish_process_shutdown();
}

#[cfg(not(target_os = "windows"))]
fn main() {}
