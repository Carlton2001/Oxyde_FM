//! What the user decided about the names a transfer finds taken. A decision is about one
//! item; what a folder holds follows it, except that no file is replaced without a decision
//! of its own: it came since the question.
use super::FileOperation;
use crate::models::error::DESTINATION_CHANGED;
use crate::models::ConflictAction::{self, KeepBoth, Replace, Skip};
use crate::utils::path_text;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

pub(super) struct Decisions<'a> {
    /// By the text of each path (`path_text`).
    actions: Option<&'a HashMap<String, ConflictAction>>,
    /// The folders holding an item to skip.
    keeping: HashSet<&'a Path>,
    /// The folders holding one that goes.
    giving: HashSet<&'a Path>,
    /// A retry asks nothing: what came since the transfer stays.
    retried: bool,
}

/// What becomes of an item, given what has its name.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Taken {
    Free,
    Merge,
    Replace,
    /// It takes a free name.
    KeepBoth,
    Skip,
    /// A folder that stays, but not all it holds.
    Open,
    /// Asked to replace a folder by a file, or the reverse.
    Clash,
}

fn text(path: &Path) -> Cow<'_, str> {
    match path.to_str() {
        Some(text) => text.into(),
        None => path_text::encode(path).into(),
    }
}

impl<'a> Decisions<'a> {
    pub(super) fn new(actions: Option<&'a HashMap<String, ConflictAction>>, retried: bool) -> Self {
        let decided = || actions.into_iter().flatten();
        let above = |skipped: bool| {
            let items = decided().filter(move |(_, action)| (**action == Skip) == skipped);
            items
                .flat_map(|(path, _)| Path::new(path).ancestors().skip(1))
                .collect()
        };
        // Only what is skipped asks about the others.
        let skips = decided().any(|(_, action)| *action == Skip);
        Self {
            actions,
            keeping: if skips { above(true) } else { HashSet::new() },
            giving: if skips { above(false) } else { HashSet::new() },
            retried,
        }
    }

    /// The decision about `path`, or about the nearest folder holding it.
    fn of(&self, path: &Path) -> Option<ConflictAction> {
        let actions = self.actions.filter(|actions| !actions.is_empty())?;
        let path = text(path);
        let mut above = Path::new(&*path).ancestors().filter_map(Path::to_str);
        above.find_map(|path| actions.get(path).copied())
    }

    /// Whether `path` stays where it is.
    pub(super) fn skips(&self, path: &Path) -> bool {
        self.of(path) == Some(Skip)
    }

    /// Whether all that `path` holds goes, itself included.
    pub(super) fn whole(&self, path: &Path) -> bool {
        self.keeping.is_empty()
            || (!self.skips(path) && !self.keeping.contains(Path::new(&*text(path))))
    }

    /// What becomes of the item `path`, whose name `existing` has: a folder or not. None when
    /// nothing has it. An error when the user has to be asked again.
    pub(super) fn taken(
        &self,
        path: &Path,
        is_directory: bool,
        existing: Option<bool>,
    ) -> io::Result<Taken> {
        let decision = self.of(path);
        Ok(match existing {
            _ if decision == Some(Skip) => {
                let gives = is_directory && self.giving.contains(Path::new(&*text(path)));
                if gives {
                    Taken::Open
                } else {
                    Taken::Skip
                }
            }
            None => Taken::Free,
            Some(_) if decision == Some(KeepBoth) => Taken::KeepBoth,
            Some(true) if is_directory => Taken::Merge,
            Some(_) if decision != Some(Replace) => Taken::Skip,
            Some(existing) if existing != is_directory => Taken::Clash,
            Some(_) if self.about(path) => Taken::Replace,
            Some(_) if self.retried => Taken::Skip,
            Some(_) => return Err(io::Error::other(DESTINATION_CHANGED)),
        })
    }

    /// Whether the conflict of `path` needs no other answer. What a folder holds goes or stays
    /// with it, but a file is replaced for an answer of its own.
    pub(super) fn settle(&self, path: &Path) -> bool {
        match self.of(path) {
            None => false,
            Some(Replace) => self.about(path),
            Some(KeepBoth | Skip) => true,
        }
    }

    /// Whether the user was asked about `path` itself.
    fn about(&self, path: &Path) -> bool {
        self.actions
            .is_some_and(|actions| actions.contains_key(&*text(path)))
    }
}

impl FileOperation {
    /// `source` is numbered, as another item of the operation has its name: a retry does with
    /// it as if the user had kept both.
    pub(super) fn numbered(&mut self, source: &Path) {
        self.resolutions
            .get_or_insert_default()
            .insert(path_text::encode(source), KeepBoth);
    }
}

#[cfg(test)]
#[path = "tests/decided.rs"]
mod tests;
