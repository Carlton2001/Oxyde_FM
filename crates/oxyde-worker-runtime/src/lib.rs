//! Worker-side process lifetime. The parent owns the sandbox and resource limits.
//! Only initialize after the start gate, before opening the document. Windows
//! handle-only codecs need no DPI setup. Flush the response before final exit.
//!
//! ```
//! fn after_start_gate() -> std::io::Result<()> {
//! oxyde_worker_runtime::initialize_preview_worker()?;
//! // Decode the document and flush the reply here.
//! oxyde_worker_runtime::finish_process_shutdown().map_err(std::io::Error::other)
//! }
//! ```

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{finish_process_shutdown, initialize_preview_worker};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    finish_failed_worker_shutdown, finish_process_shutdown, initialize_preview_worker,
};

/// Historical name shared by the standalone archive and media codecs.
pub fn finish_archive_worker_shutdown() -> Result<(), String> {
    finish_process_shutdown()
}

#[cfg(test)]
mod tests;
