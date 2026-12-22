//! The services the interface receives at startup (`oxyde_ui::services`).
use crate::updates::{self, Update};
use oxyde_ui::services::{Release, Services, ShutdownTrace, Updates};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct ReleaseUpdates;

impl Release for Update {
    fn version(&self) -> &str {
        &self.version
    }
    fn manual_download(&self) -> &str {
        Update::manual_download(self)
    }
    fn download(&self) -> Result<PathBuf, String> {
        updates::download(self)
    }
}

impl Updates for ReleaseUpdates {
    fn check(&self) -> Result<Option<Arc<dyn Release>>, String> {
        Ok(updates::check()?.map(|update| Arc::new(update) as Arc<dyn Release>))
    }
    fn launch(&self, setup: &Path) -> Result<(), String> {
        updates::launch(setup)
    }
    fn discard(&self, setup: &Path) {
        updates::discard(setup)
    }
}

struct ProcessShutdown;

impl ShutdownTrace for ProcessShutdown {
    fn requested(&self, source: &'static str) {
        crate::trace_shutdown_request(source)
    }
    fn stage(&self, stage: &'static str) {
        crate::trace_shutdown_stage(stage)
    }
}

/// One operation manager serves every window of the process.
pub(crate) fn services() -> Services {
    Services {
        file_ops: Arc::new(oxyde_lib::systems::file_ops::FileOperationManager::new()),
        updates: Arc::new(ReleaseUpdates),
        shutdown: Arc::new(ProcessShutdown),
    }
}
