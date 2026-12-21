#[cfg(target_os = "linux")]
mod archive_passwords;
#[cfg(target_os = "linux")]
mod archive_workers;
#[cfg(windows)]
mod audio_metadata;
#[cfg(target_os = "windows")]
mod copy_names;
#[cfg(target_os = "windows")]
mod deletion_history;
#[cfg(target_os = "windows")]
mod disk_images;
#[cfg(target_os = "windows")]
mod image_fields;
#[cfg(target_os = "linux")]
mod linux_preview;
#[cfg(target_os = "windows")]
mod pdf_recycle;
#[cfg(target_os = "windows")]
mod shell_transfer;
#[cfg(target_os = "windows")]
mod trash_listing;
#[cfg(target_os = "windows")]
mod trash_proof;
