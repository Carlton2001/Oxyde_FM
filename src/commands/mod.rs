pub mod archive;
#[doc(hidden)]
#[cfg(target_os = "windows")]
pub mod archive_handle_worker;
#[doc(hidden)]
pub mod archive_io_codec;
#[doc(hidden)]
pub mod archive_io_worker;
mod archive_iso_open;
#[cfg(any(test, target_os = "windows"))]
mod archive_metadata;
pub mod archive_probe;
#[cfg(test)]
mod archive_rar;
mod archive_seven_open;
#[cfg(test)]
mod archive_tar_open;
pub(crate) mod archive_verify;
#[doc(hidden)]
pub mod archive_worker;
#[doc(hidden)]
#[cfg(target_os = "windows")]
pub mod audio_handle_worker;
pub mod batch_rename;
pub mod duplicates;
#[doc(hidden)]
#[cfg(target_os = "windows")]
pub mod icon_session_worker;
#[doc(hidden)]
#[cfg(target_os = "windows")]
pub mod image_handle_worker;
pub mod io;
mod local;
#[doc(hidden)]
#[cfg(target_os = "windows")]
pub mod office_handle_worker;
pub mod ops;
pub mod search;
pub mod sidebar;
pub mod system;
pub mod volume_format;
