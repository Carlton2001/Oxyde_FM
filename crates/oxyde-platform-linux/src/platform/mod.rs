pub use oxyde_platform_api::platform::*;
pub type ViewerMediaControl = viewer_media::ViewerMediaControl<image::RgbaImage>;
use oxyde_platform_api::platform::hardware_paths as hardware;
#[path = "../../../platform-native/service.rs"]
mod service;
pub use service::platform;
use service::{audio_cover, Target};
#[path = "../../../platform-native/thumbnails.rs"]
mod thumbnails;
pub use self::linux_impl::{archive_platform, install, install_archive};
#[cfg(any(test, feature = "test-support"))]
#[path = "../../../platform-native/archive_workers.rs"]
pub mod archive_workers;
#[cfg(test)]
#[path = "../../../platform-native/built_binary.rs"]
mod built_binary;
mod linux_access;
mod linux_appearance;
mod linux_archive_io;
mod linux_archive_list;
mod linux_bulk_expand;
mod linux_cache;
mod linux_download;
mod linux_drag_extraction;
mod linux_extended_attributes;
mod linux_file_clipboard;
mod linux_file_copy;
mod linux_file_names;
mod linux_file_tree;
mod linux_gio;
mod linux_gpu;
mod linux_gstreamer;
mod linux_held;
mod linux_hidden_list;
mod linux_impl;
mod linux_instance;
mod linux_io_priority;
mod linux_kept_attributes;
mod linux_library;
mod linux_links;
mod linux_managed_folders;
mod linux_media;
mod linux_mime;
mod linux_mount_place;
mod linux_open_files;
mod linux_pdf;
mod linux_permissions;
mod linux_portal;
mod linux_preview;
mod linux_preview_quota;
mod linux_process;
mod linux_programs;
mod linux_quick_access;
mod linux_refused_names;
mod linux_rename;
mod linux_sandbox;
mod linux_settings;
mod linux_signature;
mod linux_source_selection;
mod linux_spawn;
mod linux_startup;
mod linux_startup_error;
mod linux_templates;
mod linux_terminal;
mod linux_trash;
mod linux_update;
mod linux_video;
mod linux_volumes;
mod linux_window_controls;
mod linux_worker;
mod linux_write_access;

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
    pub use super::linux_preview::{office_search_in, run_in, DEADLINE};
    pub mod listing {
        pub use super::super::linux_archive_list::{index_in, list_in, verify_in, DEADLINE};
    }
}

pub trait NativePlatform:
    MediaPlatform<image::RgbaImage, crate::utils::preview_protocol::Reply>
{
}
