#[cfg(not(test))]
mod archive_encode;
#[cfg(not(test))]
pub(crate) mod archive_io;
mod archive_move_sources;
pub mod archive_operations;
#[cfg(any(target_os = "windows", not(test)))]
pub(crate) mod archive_owned_tree;
pub(crate) mod archive_recovery;
#[cfg(not(test))]
pub(crate) mod archive_volumes;
pub(crate) mod archive_workspace;
mod compression_output;
mod compression_sources;
mod copied_source;
#[doc(hidden)]
pub mod copy_benchmark;
pub(crate) use oxyde_platform_api::systems::copy_diagnostics;
pub(crate) use oxyde_platform_api::systems::copy_durability;
mod copy_hash;
mod copy_output;
pub(crate) use oxyde_platform_api::systems::copy_stages;
mod destination_tree;
pub(crate) mod file_copy;
pub mod file_ops;
pub(crate) mod history_directories;
pub(crate) mod history_directory_attributes;
pub(crate) mod history_file_undo;
pub(crate) mod history_links;
pub(crate) mod history_move;
pub(crate) mod history_move_redo;
pub(crate) mod history_renamed_dirs;
pub(crate) mod item_rename;
mod link_moves;
pub(crate) mod new_folder_history;
pub use oxyde_platform_api::systems::quick_access_watcher;
mod source_directories;
mod source_path_set;
mod source_selection;
pub mod staging_journal;
pub(crate) mod transfer_naming;
pub mod updates;

pub(crate) mod folder_sizes;

pub(crate) mod archive_open_cache;
pub(crate) mod path_parents;

#[cfg(target_os = "windows")]
pub(crate) mod history_delete;
#[cfg(not(target_os = "windows"))]
pub(crate) mod linux_trash_history;
