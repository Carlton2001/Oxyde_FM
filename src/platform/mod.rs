pub use oxyde_platform_api::platform::*;

pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;
#[cfg(windows)]
pub type ShellNewEntry = oxyde_platform_api::platform::ShellNewEntry<image::RgbaImage>;
#[cfg(test)]
mod built_binary;
#[cfg(target_os = "windows")]
pub mod clipboard;
mod hardware;
#[cfg(target_os = "windows")]
pub mod icons;
#[cfg(not(target_os = "windows"))]
mod linux_download;
#[cfg(not(target_os = "windows"))]
mod linux_file_clipboard;
#[cfg(not(target_os = "windows"))]
mod linux_gio;
#[cfg(not(target_os = "windows"))]
mod linux_gpu;
#[cfg(not(target_os = "windows"))]
mod linux_gstreamer;
#[cfg(not(target_os = "windows"))]
mod linux_hidden_list;
#[cfg(not(target_os = "windows"))]
mod linux_impl;
#[cfg(not(target_os = "windows"))]
mod linux_instance;
#[cfg(not(target_os = "windows"))]
mod linux_io_priority;
#[cfg(not(target_os = "windows"))]
mod linux_library;
#[cfg(not(target_os = "windows"))]
mod linux_media;
#[cfg(not(target_os = "windows"))]
mod linux_open_files;
#[cfg(not(target_os = "windows"))]
mod linux_pdf;
#[cfg(not(target_os = "windows"))]
mod linux_portal;
#[cfg(not(target_os = "windows"))]
mod linux_process;
#[cfg(not(target_os = "windows"))]
mod linux_quick_access;
#[cfg(not(target_os = "windows"))]
mod linux_sandbox;
#[cfg(not(target_os = "windows"))]
mod linux_settings;
#[cfg(not(target_os = "windows"))]
mod linux_signature;
#[cfg(not(target_os = "windows"))]
mod linux_startup;
#[cfg(not(target_os = "windows"))]
mod linux_templates;
#[cfg(not(target_os = "windows"))]
mod linux_terminal;
#[cfg(not(target_os = "windows"))]
mod linux_trash;
#[cfg(not(target_os = "windows"))]
mod linux_update;
#[cfg(not(target_os = "windows"))]
mod linux_video;
#[cfg(not(target_os = "windows"))]
mod linux_volumes;
#[cfg(not(target_os = "windows"))]
mod linux_window_controls;
#[cfg(not(target_os = "windows"))]
mod linux_worker;
#[cfg(windows)]
mod memory;
#[cfg(target_os = "windows")]
pub mod network;
#[cfg(test)]
mod thread_priority;
mod thumbnails;
pub(crate) use thumbnails::{ThumbnailReaders, READERS};
#[cfg(target_os = "windows")]
mod windows_clipboard_write;
#[cfg(target_os = "windows")]
mod windows_file_clipboard;
#[cfg(target_os = "windows")]
mod windows_quick_access;
#[cfg(target_os = "windows")]
mod windows_system_paste;
#[cfg(target_os = "windows")]
mod windows_temporary;
pub(crate) fn pause_thumbnail_writes() -> impl Drop {
    thumbnail_cache::CACHE.pause()
}
#[cfg(test)]
pub mod video_thumbnail;
#[cfg(target_os = "windows")]
mod windows_disk_images;
#[cfg(target_os = "windows")]
mod windows_file_drag;
#[cfg(target_os = "windows")]
mod windows_pointer;
#[cfg(target_os = "windows")]
mod windows_system_menu;
#[cfg(target_os = "windows")]
mod windows_taskbar_progress;
#[cfg(target_os = "windows")]
mod windows_window_owner;

#[cfg(target_os = "windows")]
mod windows_archive_security;
#[cfg(target_os = "windows")]
mod windows_cache;
#[cfg(target_os = "windows")]
mod windows_cache_proof;
#[cfg(target_os = "windows")]
mod windows_com;
#[cfg(target_os = "windows")]
mod windows_drives;
#[cfg(target_os = "windows")]
mod windows_eject_holders;
#[cfg(target_os = "windows")]
mod windows_executables;
#[cfg(target_os = "windows")]
mod windows_fixed_dialog;
#[cfg(target_os = "windows")]
mod windows_format;
#[cfg(target_os = "windows")]
mod windows_hover_window;
#[cfg(target_os = "windows")]
mod windows_icon_bitmap;
#[cfg(target_os = "windows")]
mod windows_icon_cache;
#[cfg(target_os = "windows")]
mod windows_icon_persistence;
#[cfg(target_os = "windows")]
mod windows_impl;
#[cfg(target_os = "windows")]
mod windows_no_reparse;
#[cfg(target_os = "windows")]
mod windows_pdf_session;
#[cfg(target_os = "windows")]
mod windows_pdf_thumbnail;
#[cfg(target_os = "windows")]
mod windows_pdfium;
#[cfg(target_os = "windows")]
mod windows_preview_cache;
#[cfg(target_os = "windows")]
mod windows_preview_quota;
#[cfg(target_os = "windows")]
mod windows_thumbnail_bitmap;
#[cfg(target_os = "windows")]
mod windows_volumes;

#[cfg(target_os = "windows")]
mod windows_archive_source;
#[cfg(target_os = "windows")]
mod windows_broker_cancellation;
#[cfg(target_os = "windows")]
mod windows_copy_flush;
#[cfg(target_os = "windows")]
mod windows_copy_staging;
#[cfg(target_os = "windows")]
mod windows_file_copy;
#[cfg(target_os = "windows")]
mod windows_file_moves;
#[cfg(target_os = "windows")]
mod windows_file_names;
#[cfg(target_os = "windows")]
mod windows_file_tree;
#[cfg(target_os = "windows")]
mod windows_final_path;
#[cfg(target_os = "windows")]
mod windows_new_registrations;
#[cfg(target_os = "windows")]
mod windows_open_with;
#[cfg(target_os = "windows")]
mod windows_recycle_bin;
#[cfg(all(test, target_os = "windows"))]
pub(crate) mod windows_reparse_tests;
#[cfg(target_os = "windows")]
mod windows_shell;
#[cfg(target_os = "windows")]
mod windows_shell_properties;
#[cfg(target_os = "windows")]
mod windows_shell_selection;
#[cfg(target_os = "windows")]
mod windows_terminal;
#[cfg(target_os = "windows")]
mod windows_trash;
#[cfg(target_os = "windows")]
mod windows_write_access;
#[cfg(target_os = "windows")]
#[doc(hidden)]
pub mod worker_test_support;

#[cfg(not(windows))]
pub(crate) use linux_impl::archive_platform;
#[cfg(not(target_os = "windows"))]
pub use linux_impl::{install, install_archive};
#[cfg(windows)]
pub use windows_impl::install;
#[cfg(target_os = "windows")]
use windows_impl::WindowsPlatform as CurrentPlatform;

pub trait NativePlatform:
    MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
{
    /// Native fixture setup only; absent from production builds and other targets.
    #[cfg(all(test, target_os = "windows"))]
    fn set_fixture_file_attributes(
        &self,
        path: &std::path::Path,
        attributes: u32,
    ) -> Result<(), String>;

    #[cfg(all(test, target_os = "windows"))]
    fn set_fixture_case_sensitive(&self, path: &std::path::Path) -> std::io::Result<()>;
}

pub(super) struct Target(&'static dyn NativePlatform);
impl Installed for Target {
    fn service(&self) -> &dyn Platform {
        self.0
    }
}

/// The same service, specialized for the buffers used by the consumers.
pub fn platform() -> &'static dyn NativePlatform {
    (installed() as &dyn std::any::Any)
        .downcast_ref::<Target>()
        .expect("unexpected native platform")
        .0
}

/// Static dispatch avoids linking every native Platform operation into the
/// headless archive executable. Preserve the same final shutdown contract.
pub(crate) fn finish_archive_worker_shutdown() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        <CurrentPlatform as Platform>::finish_process_shutdown(&CurrentPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        archive_platform().finish_process_shutdown()
    }
}

/// Ends a worker whose request failed with exit code 1: its parent checks the
/// status and reports a failed worker, not an empty or truncated reply.
/// Only the Windows handle workers use it.
#[cfg(target_os = "windows")]
pub(crate) fn finish_failed_worker_shutdown() -> Result<(), String> {
    windows_impl::shutdown_with(1)
}

/// The elevated Oxyde a whole-disk reset starts (`--format-disk`) resets the disk and
/// exits; whether this process was that one.
#[cfg(target_os = "windows")]
pub fn run_format_helper_if_requested() -> bool {
    windows_format::run_helper_if_requested()
}

/// Internal worker dispatch; never called by the UI to bypass process isolation.
pub fn local_preview_worker_reply(
    mode: &str,
    path: &std::path::Path,
) -> crate::utils::preview_protocol::Reply {
    platform().decode_preview_worker(mode, path)
}

pub fn local_video_preview_worker(
    path: String,
    mut on_frame: impl FnMut(image::RgbaImage, std::time::Duration) -> bool,
) -> Result<(), crate::models::CommandError> {
    platform().decode_video_worker(path, &mut on_frame)
}

#[cfg(target_os = "windows")]
mod windows_shortcuts;

#[cfg(target_os = "windows")]
mod windows_trash_clipboard;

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
mod linux_extended_attributes;
#[cfg(target_os = "linux")]
mod linux_file_copy;
#[cfg(target_os = "linux")]
mod linux_file_names;
#[cfg(target_os = "linux")]
mod linux_file_tree;
#[cfg(target_os = "linux")]
mod linux_held;
#[cfg(target_os = "linux")]
mod linux_links;
#[cfg(target_os = "linux")]
mod linux_mime;
#[cfg(target_os = "linux")]
mod linux_mount_place;
#[cfg(target_os = "linux")]
mod linux_permissions;
#[cfg(target_os = "linux")]
mod linux_preview;
#[cfg(target_os = "linux")]
mod linux_preview_quota;
#[cfg(target_os = "linux")]
mod linux_rename;
#[cfg(target_os = "linux")]
mod linux_source_selection;
#[cfg(target_os = "linux")]
mod linux_write_access;
#[cfg(target_os = "windows")]
mod windows_source_selection;

#[cfg(target_os = "windows")]
mod windows_archive_io_worker;
#[cfg(target_os = "windows")]
mod windows_archive_worker;
#[cfg(target_os = "windows")]
mod windows_icon_pixels;
#[cfg(target_os = "windows")]
mod windows_icon_source;
#[cfg(target_os = "windows")]
mod windows_office_search;
#[cfg(target_os = "windows")]
mod windows_preview_worker;
#[cfg(target_os = "windows")]
mod windows_process_launch;
#[cfg(target_os = "windows")]
mod windows_resource_pressure;
#[cfg(target_os = "windows")]
mod windows_shell_delete;
#[cfg(target_os = "windows")]
mod windows_shell_delete_tracked;
#[cfg(target_os = "windows")]
mod windows_trash_restore;
#[cfg(target_os = "windows")]
mod windows_viewer_controls;
#[cfg(target_os = "windows")]
mod windows_viewer_media;
#[cfg(target_os = "windows")]
mod windows_worker_budget;
#[cfg(target_os = "windows")]
mod windows_worker_sandbox;

#[cfg(target_os = "windows")]
mod windows_cloud_roots;
#[cfg(target_os = "windows")]
mod windows_cloud_status;
#[cfg(target_os = "windows")]
mod windows_explorer_browse;
#[cfg(target_os = "windows")]
mod windows_folder_handler;
#[cfg(target_os = "windows")]
mod windows_folder_launcher;
#[cfg(target_os = "windows")]
mod windows_instance;
#[cfg(target_os = "windows")]
mod windows_jump_list;
#[cfg(target_os = "windows")]
mod windows_registry;
#[cfg(target_os = "windows")]
mod windows_relaunch;
#[cfg(target_os = "windows")]
mod windows_shell_window;
#[cfg(target_os = "windows")]
mod windows_startup;
#[cfg(target_os = "windows")]
mod windows_user_token;
#[cfg(target_os = "windows")]
mod windows_viewer_applications;
#[cfg(target_os = "windows")]
mod windows_wsl;
#[cfg(target_os = "windows")]
pub use windows_folder_launcher::run as run_folder_launcher;
#[cfg(target_os = "windows")]
mod windows_download;
#[cfg(target_os = "windows")]
mod windows_file_dialog;
#[cfg(target_os = "windows")]
mod windows_file_kind;

fn audio_cover(
    service: &dyn Platform,
    path: &std::path::Path,
    thumbnail: bool,
) -> std::io::Result<Option<image::RgbaImage>> {
    use crate::utils::preview_protocol::{self, Limits, Reply};
    let side = if thumbnail { 128 } else { 512 };
    let bytes = service.run_preview_worker(
        if thumbnail {
            "audio-cover-thumbnail"
        } else {
            "audio-cover"
        },
        path,
    )?;
    match preview_protocol::decode_with(
        &bytes,
        Limits {
            pixels: (side * side * 4) as usize,
            side,
        },
    )? {
        Reply::Images { mut frames, .. } if frames.len() == 1 => {
            Ok(Some(frames.remove(0).into_buffer()))
        }
        Reply::Text(text) if text.is_empty() => Ok(None),
        Reply::Error { detail, .. } => Err(std::io::Error::other(detail)),
        _ => Err(std::io::Error::other("Invalid audio cover reply")),
    }
}

#[cfg(test)]
#[path = "tests/installation.rs"]
mod installation_tests;
