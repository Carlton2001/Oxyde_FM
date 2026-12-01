use super::*;
use crate::models::HistoryManager;

fn operation() -> Arc<Mutex<FileOperation>> {
    Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Move,
        Vec::new(),
        None,
        None,
    )))
}

mod archive_history;
mod archive_moves;
mod archive_names;
mod archive_preparation;
mod archives;
#[cfg(target_os = "linux")]
mod caseless_destinations;
mod copy_history;
mod destination_collisions;
#[cfg(target_os = "linux")]
mod extended_attributes;
#[cfg(target_os = "linux")]
mod file_dates;
mod history_redo;
#[cfg(target_os = "linux")]
mod invalid_names;
#[cfg(target_os = "linux")]
mod link_copy;
#[cfg(target_os = "linux")]
mod linux_delete_control;
#[cfg(target_os = "linux")]
mod linux_trash_journal;
mod move_history;
mod native_copy;
#[cfg(target_os = "linux")]
mod open_file_limit;
mod progress;
mod real_archive_directories;
mod scheduler;
mod transfer_safety;
#[cfg(target_os = "linux")]
mod unread_access;
#[cfg(target_os = "linux")]
mod whole_moves;
