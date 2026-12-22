//! What the application gives the interface at startup. The implementations belong to
//! the binary, which owns the releases, their keys and the last steps of the process.
use oxyde_lib::systems::file_ops::FileOperationManager;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A release newer than this copy, as the application found it. Its location and its
/// signature stay with the application, which checks them again on download.
pub trait Release: Send + Sync {
    fn version(&self) -> &str;
    /// What a user downloads by hand: the package when published, else the release page.
    fn manual_download(&self) -> &str;
    /// The verified file, in a folder of its own that `Updates::discard` removes. Blocking.
    fn download(&self) -> Result<PathBuf, String>;
}

/// The releases of Oxyde. Every method blocks: call them off the UI thread.
pub trait Updates: Send + Sync {
    /// `None` when this copy is current or receives no releases.
    fn check(&self) -> Result<Option<Arc<dyn Release>>, String>;
    /// Installs a downloaded release; Oxyde starts again once this process has exited.
    /// A release that cannot be started is removed with its folder.
    fn launch(&self, setup: &Path) -> Result<(), String>;
    /// Removes a downloaded release that will not be installed, with its folder.
    fn discard(&self, setup: &Path);
}

/// Follows a shutdown to its end, past GPUI: see `docs/diagnostics/shutdown.md`.
/// Called from any thread, and never waits.
pub trait ShutdownTrace: Send + Sync {
    /// The first request starts the watch over a shutdown that hangs.
    fn requested(&self, source: &'static str);
    fn stage(&self, stage: &'static str);
}

/// Given once to `OxydeApp::new`, before any window opens.
pub struct Services {
    pub file_ops: Arc<FileOperationManager>,
    pub updates: Arc<dyn Updates>,
    pub shutdown: Arc<dyn ShutdownTrace>,
}

#[cfg(test)]
pub(crate) mod inert {
    use super::*;

    /// Neither releases nor a process to end.
    pub(crate) struct Inert;

    impl Updates for Inert {
        fn check(&self) -> Result<Option<Arc<dyn Release>>, String> {
            Ok(None)
        }
        fn launch(&self, _setup: &Path) -> Result<(), String> {
            Err("no updates in tests".into())
        }
        fn discard(&self, _setup: &Path) {}
    }

    impl ShutdownTrace for Inert {
        fn requested(&self, _source: &'static str) {}
        fn stage(&self, _stage: &'static str) {}
    }

    impl Default for Services {
        fn default() -> Self {
            Self {
                file_ops: Default::default(),
                updates: Arc::new(Inert),
                shutdown: Arc::new(Inert),
            }
        }
    }
}
