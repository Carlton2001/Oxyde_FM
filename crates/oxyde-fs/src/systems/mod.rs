pub(crate) mod administered_partial;
pub(crate) mod administered_undo;
pub mod archive_move_sources;
pub mod archive_recovery;
mod copied_source;
#[doc(hidden)]
pub mod copy_benchmark;
mod source_reading;
pub(crate) use oxyde_platform_api::systems::copy_diagnostics;
pub(crate) use oxyde_platform_api::systems::copy_durability;
mod copy_hash;
pub mod copy_output;
pub(crate) use oxyde_platform_api::systems::copy_stages;
pub(crate) use oxyde_platform_api::systems::kept_handles;
pub mod destination_tree;
pub mod file_copy;
pub mod file_ops;
mod given_names;
pub(crate) mod history_directories;
pub(crate) mod history_directory_attributes;
pub(crate) mod history_file_undo;
mod history_gone;
pub(crate) mod history_links;
pub(crate) mod history_move;
pub(crate) mod history_move_redo;
pub(crate) mod history_renamed_dirs;
mod history_room;
pub mod item_rename;
pub mod link_history;
mod link_moves;
pub(crate) mod new_folder_history;
pub mod pasted_file;
pub mod private_folder;
pub use oxyde_platform_api::systems::quick_access_watcher;
mod source_directories;
mod source_path_set;
pub mod source_selection;
pub mod staging_journal;
pub(crate) mod transfer_naming;

pub(crate) mod folder_sizes;

pub(crate) mod path_parents;

#[cfg(target_os = "windows")]
pub(crate) mod history_delete;
#[cfg(not(target_os = "windows"))]
pub(crate) mod linux_trash_history;
