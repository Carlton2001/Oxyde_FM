use super::*;
use crate::models::HistoryManager;
use crate::platform::platform;
use crate::systems::file_ops::FileOpType;
use std::sync::atomic::{AtomicBool, Ordering};

fn operation() -> Arc<Mutex<FileOperation>> {
    Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        Vec::new(),
        None,
        None,
    )))
}

async fn finished(manager: &FileOperationManager, id: &str) -> FileOperation {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let op = manager.get_operation(id).unwrap();
            if matches!(
                op.status,
                OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
            ) {
                return op;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

async fn execute(history: Arc<HistoryManager>, op: FileOperation) -> FileOperation {
    let manager = FileOperationManager::new();
    let id = manager.queue_operation_on(&tokio::runtime::Handle::current(), history, op);
    finished(&manager, &id).await
}

mod archive_history;
mod archive_moves;
mod archive_names;
mod archive_preparation;
mod archives;
#[cfg(windows)]
mod junctions;
mod kept_both;
#[cfg(target_os = "linux")]
mod link_copy;
mod new_folder;
mod read_only;
mod real_archive_directories;
mod retry;
#[cfg(windows)]
mod trash_transfer;
