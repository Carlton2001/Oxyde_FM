pub use oxyde_platform_api::platform::*;

pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;
pub type ShellNewEntry = oxyde_platform_api::platform::ShellNewEntry<image::RgbaImage>;
#[cfg(test)]
#[path = "../../../platform-native/built_binary.rs"]
mod built_binary;
pub mod clipboard;
mod hardware;
pub mod icons;
mod memory;
pub mod network;
#[path = "../../../platform-native/service.rs"]
mod service;
mod windows_administrator;
mod windows_archive_io_worker;
mod windows_archive_security;
mod windows_archive_source;
mod windows_archive_worker;
mod windows_bitlocker;
mod windows_broker_cancellation;
mod windows_browsable_file;
mod windows_cache;
mod windows_cache_proof;
mod windows_clipboard_write;
#[cfg(test)]
#[path = "../../../platform-native/windows_closed_folder_tests.rs"]
mod windows_closed_folder_tests;
mod windows_cloud_roots;
mod windows_cloud_status;
mod windows_com;
mod windows_copy_flush;
mod windows_copy_staging;
mod windows_credential_dialog;
mod windows_dib;
mod windows_disk_images;
mod windows_download;
mod windows_drives;
mod windows_drop_on_file;
mod windows_eject_holders;
mod windows_executables;
mod windows_explorer_browse;
mod windows_file_clipboard;
mod windows_file_copy;
mod windows_file_dialog;
mod windows_file_drag;
mod windows_file_kind;
mod windows_file_moves;
mod windows_file_names;
mod windows_file_tree;
mod windows_final_path;
mod windows_fixed_dialog;
mod windows_folder_handler;
mod windows_folder_launcher;
mod windows_format;
mod windows_held_names;
mod windows_hover_window;
mod windows_icon_bitmap;
mod windows_icon_cache;
mod windows_icon_persistence;
mod windows_icon_pixels;
mod windows_icon_source;
mod windows_impl;
mod windows_inherited_rights;
mod windows_instance;
mod windows_jump_list;
mod windows_kept_attributes;
mod windows_links;
mod windows_managed_folders;
mod windows_mirrored_video;
mod windows_new_registrations;
mod windows_no_reparse;
mod windows_office_search;
mod windows_open_with;
mod windows_pdf_session;
mod windows_pdf_thumbnail;
mod windows_pdfium;
mod windows_pointer;
mod windows_portable;
mod windows_preview_cache;
mod windows_preview_quota;
mod windows_preview_worker;
mod windows_process_launch;
mod windows_quick_access;
mod windows_recycle_bin;
mod windows_registry;
mod windows_relaunch;
#[cfg(test)]
#[path = "../../../platform-native/windows_reparse_tests.rs"]
mod windows_reparse_tests;
mod windows_resource_pressure;
mod windows_share_login;
mod windows_shell;
mod windows_shell_delete;
mod windows_shell_delete_tracked;
mod windows_shell_properties;
mod windows_shell_selection;
mod windows_shell_window;
mod windows_shortcuts;
mod windows_source_selection;
mod windows_startup;
mod windows_system_menu;
mod windows_system_paste;
mod windows_taskbar_progress;
mod windows_temporary;
mod windows_terminal;
mod windows_thumbnail_bitmap;
mod windows_trash;
mod windows_trash_clipboard;
mod windows_trash_restore;
mod windows_user_token;
mod windows_viewer_applications;
mod windows_viewer_controls;
mod windows_viewer_media;
mod windows_volume_space;
mod windows_volumes;
mod windows_window_owner;
mod windows_worker_budget;
mod windows_worker_sandbox;
mod windows_write_access;
mod windows_wsl;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod worker_test_support;
pub use service::platform;
use service::{audio_cover, Target};
#[path = "../../../platform-native/thumbnails.rs"]
mod thumbnails;
pub use windows_folder_launcher::run as run_folder_launcher;
pub use windows_impl::install;

pub fn run_format_helper_if_requested() -> bool {
    windows_format::run_helper_if_requested()
}
#[cfg(feature = "test-support")]
#[path = "../../../platform-native/archive_workers.rs"]
mod archive_workers;

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod fixtures {
    pub use super::archive_workers::ArchiveWorkers;
    pub mod cache {
        pub use super::super::thumbnails::{
            cached_thumbnail, decode_thumbnail_image, load_cached_thumbnail, load_source_thumbnail,
            write_thumbnail_cache, CacheCodec,
        };
    }
    pub use super::{
        windows_pdf_session::{open_fixture, write_pdf},
        windows_preview_worker::{run_audio_metadata_in, with_fields_session},
        windows_trash_clipboard::{apartment, shell_transfer},
    };
}

pub trait NativePlatform:
    MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
{
    /// Native fixture setup only; absent from production builds.
    #[cfg(feature = "test-support")]
    fn set_fixture_file_attributes(
        &self,
        path: &std::path::Path,
        attributes: u32,
    ) -> Result<(), String>;

    #[cfg(feature = "test-support")]
    fn set_fixture_case_sensitive(&self, path: &std::path::Path) -> std::io::Result<()>;
}
