pub use oxyde_platform_api::platform::*;
pub(crate) fn pause_thumbnail_writes() -> impl Drop {
    thumbnail_cache::CACHE.pause()
}

#[cfg(all(test, windows))]
pub(crate) use oxyde_platform_windows::platform::fixtures;
#[cfg(all(test, windows))]
#[path = "../../../platform-native/built_binary.rs"]
pub(crate) mod built_binary;
#[cfg(all(test, windows))]
#[path = "../../../platform-native/windows_closed_folder_tests.rs"]
pub(crate) mod windows_closed_folder_tests;
#[cfg(all(test, windows))]
#[path = "../../../platform-native/windows_reparse_tests.rs"]
pub(crate) mod windows_reparse_tests;
