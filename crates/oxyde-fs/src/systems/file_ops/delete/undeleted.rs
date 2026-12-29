//! What a permanent deletion leaves in place: the selected items refused, and those that
//! kept a selected folder. The rest goes without them.
use crate::models::error::{DeleteAccessDenied, DeleteBatchFailure};
use crate::platform::platform;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Mutex;

struct Left {
    /// Position of the selected item, for a report in the order of the selection.
    selected: usize,
    name: String,
    failure: String,
}

#[derive(Default)]
struct Record {
    count: usize,
    /// Some were inside a selected folder.
    inside: bool,
    /// The removal of a selected folder ended early.
    unfinished: bool,
    /// The selected items they belong to.
    selected: std::collections::HashSet<usize>,
    named: Vec<Left>,
}

#[derive(Default)]
pub(in super::super) struct Undeleted(Mutex<Record>);

impl Undeleted {
    /// `path` stays: the item selected at `index`, or something inside it. An error when
    /// the others would stay too.
    pub(super) fn keep(
        &self,
        index: usize,
        selected: &Path,
        path: &Path,
        error: io::Error,
        alone: bool,
    ) -> io::Result<()> {
        let inside = path != selected;
        if inside
            && (super::super::failures::concerns_volume(&error)
                || !selected
                    .parent()
                    .is_none_or(|folder| platform().volume_answers(folder)))
        {
            self.ended_early();
            return Err(error);
        }
        self.left(index, selected, path, &error, || {
            failure(path, &error, alone)
        });
        Ok(())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.lock().unwrap().count == 0
    }

    /// Whether something of the item selected at `index` stays.
    pub(super) fn concerns(&self, index: usize) -> bool {
        self.0.lock().unwrap().selected.contains(&index)
    }

    /// The rest of a selected folder stays too.
    pub(in super::super) fn ended_early(&self) {
        self.0.lock().unwrap().unfinished = true;
    }

    /// `path` stays, as `keep` tells it.
    pub(in super::super) fn left(
        &self,
        index: usize,
        selected: &Path,
        path: &Path,
        error: &io::Error,
        failure: impl FnOnce() -> String,
    ) {
        let mut record = self.0.lock().unwrap();
        record.count += 1;
        record.selected.insert(index);
        record.inside |= path != selected;
        if record.named.len() >= DeleteBatchFailure::NAMED {
            return;
        }
        log::warn!(target: super::super::FILE_OPS_LOG_TARGET, "delete_item_failed path={path:?} error={error}");
        let below = selected
            .parent()
            .and_then(|folder| path.strip_prefix(folder).ok());
        record.named.push(Left {
            selected: index,
            name: below.unwrap_or(path).to_string_lossy().into_owned(),
            failure: failure(),
        });
    }

    /// The report of a selection of `total` items.
    pub(in super::super) fn outcome(&self, total: usize) -> Result<(), String> {
        let mut record = self.0.lock().unwrap();
        // Whichever worker hit them first.
        record.named.sort_by_key(|left| left.selected);
        let Some(first) = record.named.first().map(|left| left.failure.clone()) else {
            return Ok(());
        };
        // An item selected alone needs no list.
        if total <= 1 && !record.inside {
            return Err(first);
        }
        Err(DeleteBatchFailure {
            failed: record.count,
            total: (!record.inside).then_some(total),
            unfinished: record.unfinished,
            names: record.named.drain(..).map(|left| left.name).collect(),
            first,
        }
        .to_string())
    }
}

pub(super) fn failure(path: &Path, error: &io::Error, alone: bool) -> String {
    match error.kind() {
        ErrorKind::PermissionDenied => DeleteAccessDenied {
            path: path.to_string_lossy().into_owned(),
        }
        .to_string(),
        ErrorKind::StorageFull if alone => "error_disk_full".to_string(),
        _ => format!("Failed to delete {path:?}: {error}"),
    }
}

#[cfg(test)]
#[path = "tests/undeleted.rs"]
mod tests;
