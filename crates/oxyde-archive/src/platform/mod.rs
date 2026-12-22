pub use oxyde_platform_api::platform::*;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use oxyde_platform_linux::platform::fixtures;
#[cfg(all(test, windows))]
#[path = "../../../platform-native/windows_reparse_tests.rs"]
pub(crate) mod windows_reparse_tests;
