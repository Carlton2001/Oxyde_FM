pub use crate::preview_readers::local_preview_worker_reply;
#[cfg(windows)]
pub use oxyde_platform_windows::platform::*;
pub(crate) use oxyde_worker_runtime::finish_archive_worker_shutdown;
#[cfg(windows)]
pub(crate) use oxyde_worker_runtime::finish_failed_worker_shutdown;
pub(crate) fn pause_thumbnail_writes() -> impl Drop {
    thumbnail_cache::CACHE.pause()
}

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
#[path = "../../crates/platform-native/windows_reparse_tests.rs"]
pub(crate) mod windows_reparse_tests;
pub fn local_video_preview_worker(
    path: String,
    mut on_frame: impl FnMut(image::RgbaImage, std::time::Duration) -> bool,
) -> Result<(), crate::models::CommandError> {
    platform().decode_video_worker(path, &mut on_frame)
}

#[cfg(all(test, windows))]
mod thumbnails;
#[cfg(target_os = "linux")]
pub use oxyde_platform_api::platform::*;
pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;
#[cfg(target_os = "linux")]
use oxyde_platform_api::platform::hardware_paths as hardware;
#[cfg(target_os = "linux")]
#[path = "../../crates/platform-native/service.rs"]
mod service;
#[cfg(target_os = "linux")]
pub use service::platform;
#[cfg(target_os = "linux")]
use service::{audio_cover, Target};
#[cfg(target_os = "linux")]
#[path = "../../crates/platform-native/thumbnails.rs"]
mod thumbnails;
#[cfg(target_os = "linux")]
pub(crate) use self::linux_impl::archive_platform;
#[cfg(target_os = "linux")]
pub use self::linux_impl::{install, install_archive};
#[cfg(target_os = "linux")]
pub(crate) use thumbnails::{ThumbnailReaders, READERS};
#[cfg(target_os = "linux")]
mod linux_access;
#[cfg(target_os = "linux")]
mod linux_archive_io;
#[cfg(target_os = "linux")]
mod linux_archive_list;
#[cfg(target_os = "linux")]
mod linux_bulk_expand;
#[cfg(target_os = "linux")]
mod linux_cache;
#[cfg(target_os = "linux")]
mod linux_download;
#[cfg(target_os = "linux")]
mod linux_extended_attributes;
#[cfg(target_os = "linux")]
mod linux_file_clipboard;
#[cfg(target_os = "linux")]
mod linux_file_copy;
#[cfg(target_os = "linux")]
mod linux_file_names;
#[cfg(target_os = "linux")]
mod linux_file_tree;
#[cfg(target_os = "linux")]
mod linux_gio;
#[cfg(target_os = "linux")]
mod linux_gpu;
#[cfg(target_os = "linux")]
mod linux_gstreamer;
#[cfg(target_os = "linux")]
mod linux_held;
#[cfg(target_os = "linux")]
mod linux_hidden_list;
#[cfg(target_os = "linux")]
mod linux_impl;
#[cfg(target_os = "linux")]
mod linux_instance;
#[cfg(target_os = "linux")]
mod linux_io_priority;
#[cfg(target_os = "linux")]
mod linux_library;
#[cfg(target_os = "linux")]
mod linux_links;
#[cfg(target_os = "linux")]
mod linux_media;
#[cfg(target_os = "linux")]
mod linux_mime;
#[cfg(target_os = "linux")]
mod linux_mount_place;
#[cfg(target_os = "linux")]
mod linux_open_files;
#[cfg(target_os = "linux")]
mod linux_pdf;
#[cfg(target_os = "linux")]
mod linux_permissions;
#[cfg(target_os = "linux")]
mod linux_portal;
#[cfg(target_os = "linux")]
mod linux_preview;
#[cfg(target_os = "linux")]
mod linux_preview_quota;
#[cfg(target_os = "linux")]
mod linux_process;
#[cfg(target_os = "linux")]
mod linux_quick_access;
#[cfg(target_os = "linux")]
mod linux_rename;
#[cfg(target_os = "linux")]
mod linux_sandbox;
#[cfg(target_os = "linux")]
mod linux_settings;
#[cfg(target_os = "linux")]
mod linux_signature;
#[cfg(target_os = "linux")]
mod linux_source_selection;
#[cfg(target_os = "linux")]
mod linux_startup;
#[cfg(target_os = "linux")]
mod linux_templates;
#[cfg(target_os = "linux")]
mod linux_terminal;
#[cfg(target_os = "linux")]
mod linux_trash;
#[cfg(target_os = "linux")]
mod linux_update;
#[cfg(target_os = "linux")]
mod linux_video;
#[cfg(target_os = "linux")]
mod linux_volumes;
#[cfg(target_os = "linux")]
mod linux_window_controls;
#[cfg(target_os = "linux")]
mod linux_worker;
#[cfg(target_os = "linux")]
mod linux_write_access;
#[cfg(all(test, target_os = "linux"))]
pub(crate) mod fixtures {
    pub use super::linux_preview::{office_search_in, run_in, DEADLINE};
    pub mod listing {
        pub use super::super::linux_archive_list::{index_in, list_in, verify_in, DEADLINE};
    }
}

#[cfg(target_os = "linux")]
pub trait NativePlatform:
    MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
{
}
