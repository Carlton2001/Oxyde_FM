pub use crate::preview_readers::local_preview_worker_reply;
pub use oxyde_platform_api::platform::*;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use oxyde_platform_linux::platform::fixtures;
#[cfg(target_os = "linux")]
pub(crate) use oxyde_platform_linux::platform::{archive_platform, ThumbnailReaders, READERS};
#[cfg(target_os = "linux")]
pub use oxyde_platform_linux::platform::{install, install_archive, platform, NativePlatform};
#[cfg(all(test, windows))]
pub(crate) use oxyde_platform_windows::platform::fixtures;
#[cfg(windows)]
pub use oxyde_platform_windows::platform::{
    clipboard, icons, install, network, platform, run_folder_launcher,
    run_format_helper_if_requested, worker_test_support, NativePlatform, ShellNewEntry,
};
#[cfg(windows)]
pub(crate) use oxyde_platform_windows::platform::{ThumbnailReaders, READERS};
pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;
pub(crate) use oxyde_worker_runtime::finish_archive_worker_shutdown;
#[cfg(windows)]
pub(crate) use oxyde_worker_runtime::finish_failed_worker_shutdown;

#[cfg(test)]
#[path = "../../crates/platform-native/built_binary.rs"]
pub(crate) mod built_binary;
#[cfg(test)]
#[path = "tests/installation.rs"]
mod installation_tests;
#[cfg(test)]
mod thread_priority;
#[cfg(test)]
pub mod video_thumbnail;
#[cfg(all(test, windows))]
// Thumbnail fixtures only create junctions. Archive tests also retarget them.
#[allow(dead_code, unused_imports)]
#[path = "../../crates/platform-native/windows_reparse_tests.rs"]
pub(crate) mod windows_reparse_tests;
pub fn local_video_preview_worker(
    path: String,
    mut on_frame: impl FnMut(image::RgbaImage, std::time::Duration) -> bool,
) -> Result<(), crate::models::CommandError> {
    platform().decode_video_worker(path, &mut on_frame)
}

#[cfg(test)]
mod thumbnails;
