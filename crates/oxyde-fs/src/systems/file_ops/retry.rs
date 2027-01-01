//! A failed operation run again, for what the failure left: once its archive is unlocked, for
//! the files a phone or a camera did not give, or for the items the user skipped. What was
//! done is not done twice and the conflict decisions still apply.
use super::archives::archive_operations;
use super::{left_out, portable, FileOpType, FileOperation, FileOperationManager};
use super::{ItemOutcome, OpStatus};
use crate::models::error::{FilesNotGiven, MemberLeft, PORTABLE_DEVICE_GONE};
use crate::utils::device_media;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

impl FileOperationManager {
    /// Operation `id` again for the sources its failure left untouched, with its conflict
    /// decisions and settings. None when nothing is left, or when a source may hold part of
    /// the work: running it again could do that part twice.
    pub fn untouched_retry(&self, id: &str) -> Option<FileOperation> {
        let operations = self.operations.lock().unwrap();
        let operation = operations.get(id)?.lock().unwrap();
        operation.untouched_retry()
    }

    /// Transfer `id` again for what it left out, or for all that its device did not give once
    /// unplugged, each into the folder that lacks it. A retry that failed is run again for
    /// what it still lacks. None when the transfer ended otherwise.
    pub fn left_out_retry(&self, id: &str) -> Option<FileOperation> {
        let operations = self.operations.lock().unwrap();
        let operation = operations.get(id)?.lock().unwrap();
        operation.left_out_retry()
    }

    /// What to tell of the files that transfer `id`, stopped or failed, leaves from a damaged
    /// archive.
    pub fn kept_unverified(&self, id: &str) -> Option<FilesNotGiven> {
        let operations = self.operations.lock().unwrap();
        let operation = operations.get(id)?.lock().unwrap();
        operation.kept_unverified()
    }

    /// Whether transfer `id` ended having copied all but links that its archives hold, or what
    /// a damaged one could not prove.
    pub fn gave_all_but_links(&self, id: &str) -> bool {
        let operations = self.operations.lock().unwrap();
        let Some(operation) = operations.get(id) else {
            return false;
        };
        let op = operation.lock().unwrap();
        matches!(&op.status, OpStatus::Error(error)
            if op.left_out.files.is_empty()
                && (op.archive_unverified || !op.archived_left.is_empty())
                && op.archived_left.iter().all(|(_, cause)| *cause != MemberLeft::Damaged)
                && op.without_left_out().as_ref() == Err(error))
    }

    /// The sources of a retry under the names they have now, then those the device no longer
    /// has: an iPhone set to its originals since names its photos otherwise. Any other
    /// operation keeps its sources.
    pub(super) fn find_again(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
    ) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
        let first = match sources.first() {
            Some(first) if op.lock().unwrap().retried() => first.clone(),
            _ => return Ok((sources, Vec::new())),
        };
        let mut names = Self::present(op, &sources)?;
        if names.iter().all(Option::is_none) {
            if crate::platform::platform().reach_device(&first) {
                names = Self::present(op, &sources)?;
            }
            if names.iter().all(Option::is_none) && !answers(&first) {
                return Err(PORTABLE_DEVICE_GONE.into());
            }
        }
        let mut taken: HashSet<PathBuf> = sources.iter().cloned().collect();
        let (mut found, mut missing) = (Vec::new(), Vec::new());
        let mut renamed = HashMap::new();
        for (source, name) in sources.into_iter().zip(names) {
            match name {
                Some(name) if name == source => found.push(source),
                Some(name) if taken.insert(name.clone()) => {
                    found.push(name.clone());
                    renamed.insert(source, name);
                }
                _ => missing.push(source),
            }
        }
        if !renamed.is_empty() {
            op.lock().unwrap().renamed(renamed);
        }
        Ok((found, missing))
    }

    /// The name under which each source is on its device, if it is.
    fn present(
        op: &Arc<Mutex<FileOperation>>,
        sources: &[PathBuf],
    ) -> Result<Vec<Option<PathBuf>>, String> {
        let mut devices = portable::Devices::default();
        let archives = archive_operations();
        let mut present = |path: &Path| {
            // Its archive tells once it is opened.
            if archives.virtual_source(path) {
                return Ok(true);
            }
            if !portable::is_portable(path) {
                return Ok(path.symlink_metadata().is_ok());
            }
            let found = path.to_str().map(|path| devices.entry(path)).transpose();
            found
                .map(|entry| entry.flatten().is_some())
                .map_err(|error| {
                    log::warn!("Device not reached again: {error}");
                    PORTABLE_DEVICE_GONE.to_string()
                })
        };
        let mut names = Vec::with_capacity(sources.len());
        for source in sources {
            Self::archive_checkpoint(op)?;
            let others = on_device(source)
                .then(|| source.to_str().map(device_media::renamed_photo))
                .flatten();
            let candidates = others.unwrap_or_default().into_iter().map(PathBuf::from);
            let mut name = None;
            for candidate in std::iter::once(source.clone()).chain(candidates) {
                if present(&candidate)? {
                    name = Some(candidate);
                    break;
                }
            }
            names.push(name);
        }
        Ok(names)
    }
}

fn on_device(path: &Path) -> bool {
    portable::is_portable(path) || left_out::device_root(path).is_some()
}

/// Whether the device holding `path` still shows its files. A folder of the computer has
/// none to lose.
fn answers(path: &Path) -> bool {
    if portable::is_portable(path) {
        return portable::shows_files(path);
    }
    left_out::device_root(path).is_none_or(|root| {
        std::fs::read_dir(root).is_ok_and(|mut entries| entries.next().is_some())
    })
}

/// The folders `folder` of the destination stands for, which hold `source` and which a move
/// removes once they are empty: the outermost first, with where each goes.
pub(super) fn moved_folders(
    source: &Path,
    destination: &Path,
    folder: &Path,
) -> Vec<(PathBuf, PathBuf)> {
    let above = source.ancestors().zip(destination.ancestors()).skip(1);
    let mut folders: Vec<_> = above
        .take(folder.components().count())
        .map(|(source, destination)| (source.to_path_buf(), destination.to_path_buf()))
        .collect();
    folders.reverse();
    folders
}

impl FileOperation {
    /// Whether this completes an earlier transfer. The folders of a drag out name where
    /// each item goes without that.
    pub(super) fn retried(&self) -> bool {
        !self.for_drag && !self.folders.is_empty()
    }

    pub(super) fn untouched_retry(&self) -> Option<FileOperation> {
        // What a drag out writes is for the application it went to, which has its answer.
        if self.for_drag || !FileOperationManager::is_final(&self.status) {
            return None;
        }
        let outcomes = self.snapshot_item_outcomes();
        let mut remaining = Vec::new();
        for source in &self.sources {
            match outcomes.get(source)? {
                ItemOutcome::Completed | ItemOutcome::Skipped => {}
                ItemOutcome::NotProcessed | ItemOutcome::Pending => remaining.push(source.clone()),
                ItemOutcome::InProgress
                | ItemOutcome::Partial
                | ItemOutcome::Failed
                | ItemOutcome::Interrupted
                | ItemOutcome::Unknown => return None,
            }
        }
        if remaining.is_empty() {
            return None;
        }
        Some(self.again(remaining))
    }

    pub(super) fn left_out_retry(&self) -> Option<FileOperation> {
        let OpStatus::Error(error) = &self.status else {
            return None;
        };
        if self.for_drag {
            return None;
        }
        let missing: Vec<(PathBuf, PathBuf)> = if !self.folders.is_empty() {
            let done = |outcome| matches!(outcome, ItemOutcome::Completed | ItemOutcome::Skipped);
            self.sources
                .iter()
                .zip(self.item_states())
                .filter(|(_, outcome)| !done(*outcome))
                .filter_map(|(source, _)| Some((source.clone(), self.folders.get(source)?.clone())))
                .collect()
        } else if self.left_out.gone || self.without_left_out().as_ref() == Err(error) {
            self.left_out.files.clone()
        } else {
            // It stopped before its end: the files it did not reach are missing too.
            return None;
        };
        let settled: HashSet<&PathBuf> = self.left_out.settled.iter().collect();
        let missing: Vec<_> = missing
            .into_iter()
            .filter(|(source, _)| !settled.contains(source))
            .collect();
        if missing.is_empty() || !matches!(self.op_type, FileOpType::Copy | FileOpType::Move) {
            return None;
        }
        let mut retry = self.again(missing.iter().map(|(source, _)| source.clone()).collect());
        retry.folders = missing.into_iter().collect();
        retry.left_out.links = self.left_out.links.clone();
        Some(retry)
    }

    /// The same operation for `remaining` only.
    fn again(&self, remaining: Vec<PathBuf>) -> FileOperation {
        // Decisions are keyed by path: those of the sources done would be dead weight.
        let sources: HashSet<&Path> = remaining.iter().map(PathBuf::as_path).collect();
        let mut holding = HashSet::new();
        for source in &remaining {
            for folder in source.ancestors() {
                // Those above are then known too.
                if !holding.insert(folder) {
                    break;
                }
            }
        }
        let resolutions = self.resolutions.as_ref().map(|resolutions| {
            resolutions
                .iter()
                .filter(|(path, _)| {
                    let path = &crate::utils::path_text::decode(path);
                    holding.contains(path.as_path())
                        || path.ancestors().any(|path| sources.contains(path))
                })
                .map(|(path, action)| (path.clone(), *action))
                .collect()
        });
        let mut retry = FileOperation::new(
            self.op_type.clone(),
            remaining,
            self.requested_destination.clone(),
            resolutions,
        );
        retry.agreement = Arc::new(self.agreement.anew());
        retry.compression_quality = self.compression_quality.clone();
        retry.archive_qualities = self.archive_qualities.clone();
        retry.archive_context = self.archive_context.clone();
        retry.copy_name_suffix = self.copy_name_suffix.clone();
        retry.set_turbo(self.turbo_flag.load(Ordering::Relaxed));
        retry.questions.attend(self.questions.attended());
        retry
    }

    /// The sources `names` holds go on under the name it gives, at the same place in the list.
    fn renamed(&mut self, names: HashMap<PathBuf, PathBuf>) {
        for source in &mut self.sources {
            if let Some(name) = names.get(source) {
                source.clone_from(name);
            }
        }
        self.first_sources =
            super::overview::first_by_name(&self.sources, super::overview::PREVIEW_LEN);
        for (path, name) in names {
            if let Some(progress) = self.item_progress.remove(&path) {
                self.item_progress.insert(name.clone(), progress);
            }
            if let Some(folder) = self.folders.remove(&path) {
                self.folders.insert(name, folder);
            }
        }
    }

    /// Goes on without `sources`, which the device of a retry no longer has.
    pub(super) fn not_found_again(&mut self, sources: &[PathBuf]) {
        // The code of a missing file on every system, which the interface words.
        let cause = std::io::Error::from_raw_os_error(2);
        for source in sources {
            let folder = self.folders.get(source).cloned().unwrap_or_default();
            let message = format!("Cannot find {source:?}: {cause}");
            self.total_files += 1;
            self.leave_out(source, &folder, 0, message);
        }
    }
}

#[cfg(test)]
#[path = "tests/retry.rs"]
mod tests;
