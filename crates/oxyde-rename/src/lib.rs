//! Batch rename names: recipes, rules, the names and conflicts they give, from data the
//! caller provides. Entries are captured, folders listed, content fields read and
//! changes prepared and published by the caller. Each folder's file system gives the
//! normalization that tells two names apart.
//!
//! ```
//! use oxyde_rename::commands::batch_rename::{directory_order, Conflict};
//! use std::ffi::OsStr;
//! let fold = |name: &OsStr| name.to_ascii_lowercase();
//! let listing = ["a.txt", "B.txt"].map(OsStr::new);
//! // A name another entry holds, whatever its case, is not free.
//! let order = directory_order(fold, listing, &[("a.txt", "b.TXT")]);
//! assert_eq!(order, Err(vec![Conflict::Occupied(0)]));
//! ```
pub mod commands;
