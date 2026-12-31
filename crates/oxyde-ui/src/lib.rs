//! The interface of Oxyde: its views, their state and tasks. The binary gives it the
//! services of the process (`services`) and the platform before opening a window.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod app;
pub mod assets;
pub(crate) mod audio_covers;
pub mod components;
pub(crate) mod date_groups;
pub(crate) mod elements;
pub(crate) mod errors;
pub(crate) mod file_types;
pub mod format;
pub(crate) mod gallery;
pub(crate) mod held_videos;
pub mod i18n;
pub(crate) mod image_preview;
pub mod memory_diagnostics;
pub(crate) mod paths;
pub(crate) mod platform;
pub(crate) mod portable_previews;
pub(crate) mod preview_budget;
pub(crate) mod preview_disk;
pub(crate) mod preview_jobs;
// The bridge of the native hosts: the interface only decodes whole replies.
#[allow(dead_code, unused_imports)]
#[path = "../../platform-native/preview_protocol.rs"]
pub(crate) mod preview_protocol;
mod preview_readers;
pub mod preview_worker;
pub(crate) mod scale;
pub mod services;
pub(crate) mod shortcuts;
pub(crate) mod style;
pub mod theme;
pub mod thumbnail_readers;
pub(crate) mod window_geometry;
pub(crate) mod workspace;

/// Wayland `app_id` and X11 class of every Oxyde window: GNOME finds the desktop
/// entry and icon of that name to group the windows and show them in the dash.
pub const APP_ID: &str = "io.github.Carlton2001.Oxyde";

/// Every titled Oxyde window draws its own frame: asked for server decorations, KDE would
/// add a title bar above Oxyde's. Compositors without client decorations still give theirs.
pub fn window_decorations() -> Option<gpui::WindowDecorations> {
    cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client)
}

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn install_test_platform() {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    thumbnail_readers::install();
    oxyde_archive::systems::archive_operations::install();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod native_tests;
