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

/// Tests that fill the trash of the user take turns: listing it holds its records for a moment.
fn the_trash() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

mod archive_preparation;
#[cfg(target_os = "linux")]
mod caseless_destinations;
mod copy_history;
mod decisions;
mod destination_collisions;
#[cfg(target_os = "linux")]
mod extended_attributes;
#[cfg(target_os = "linux")]
mod file_dates;
mod history_redo;
#[cfg(target_os = "linux")]
mod invalid_names;
mod kept_both;
#[cfg(target_os = "windows")]
mod kept_folders;
#[cfg(target_os = "linux")]
mod link_copy;
#[cfg(target_os = "linux")]
mod linux_delete_control;
#[cfg(target_os = "linux")]
mod linux_iphone_photos;
#[cfg(target_os = "linux")]
mod linux_phone_folder;
#[cfg(target_os = "linux")]
mod linux_trash_journal;
mod move_history;
mod native_copy;
#[cfg(target_os = "linux")]
mod open_file_limit;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod other_names;
mod progress;
mod promises;
mod restored_over;
mod scheduler;
#[cfg(target_os = "linux")]
mod shared_copies;
mod transfer_safety;
#[cfg(target_os = "linux")]
mod unread_access;
#[cfg(target_os = "linux")]
mod whole_moves;
#[cfg(target_os = "windows")]
mod windows_links;
#[cfg(target_os = "windows")]
mod windows_out_of_trash;
#[cfg(target_os = "windows")]
mod windows_whole_moves;
