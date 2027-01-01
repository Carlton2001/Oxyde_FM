#[cfg(not(test))]
mod archive_encode;
#[cfg(not(test))]
pub(crate) mod archive_follow;
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod archive_index;
#[cfg(not(test))]
pub(crate) mod archive_io;
pub(crate) mod archive_links;
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod archive_members;
pub(crate) mod archive_open_cache;
pub mod archive_operations;
#[cfg(any(target_os = "windows", not(test)))]
pub(crate) mod archive_owned_tree;
#[cfg(not(test))]
pub(crate) mod archive_questions;
mod archive_unchanged;
#[cfg(any(not(test), unix))]
pub(crate) mod archive_volumes;
pub(crate) mod archive_workspace;
mod compression_output;
mod compression_sources;
#[cfg(any(target_os = "windows", not(test)))]
#[cfg_attr(test, allow(dead_code))]
mod output_completion;
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod output_durability;
#[cfg(any(target_os = "windows", not(test)))]
pub(crate) use oxyde_fs::systems::destination_tree;
pub(crate) use oxyde_fs::systems::file_ops;
pub(crate) use oxyde_fs::systems::{
    archive_move_sources, archive_recovery, copy_output, file_copy, item_rename, source_selection,
};
pub(crate) use oxyde_platform_api::systems::kept_handles;
#[cfg(any(target_os = "windows", not(test)))]
#[cfg_attr(test, allow(dead_code))]
mod sources_ahead;
pub(crate) mod path_parents {
    pub(crate) use oxyde_platform_api::systems::path_parents::HeldParents;
}
