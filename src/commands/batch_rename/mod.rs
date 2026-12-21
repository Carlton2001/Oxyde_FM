//! Batch rename: the names come from oxyde-rename. Here the entries are captured and their
//! content read for the preview (`evaluate`), then the exact names shown are published
//! (`execute`). The preview never writes; a proposed name is checked again on disk.
pub use oxyde_rename::commands::batch_rename::*;

mod batch;
mod execution;
pub use batch::{evaluate, explain, Cache, Evaluation};
pub use execution::*;
