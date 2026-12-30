//! What a transfer planned, and what leaves the plan with an item it goes on without.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOpType, FileOperation};
use super::archived_links::ArchivedLink;
use crate::platform::ProtectedChange;
use crate::systems::given_names::follow;
use crate::systems::source_directories::SourceDirectories;
use crate::systems::source_selection::{SelectedFile, SelectedLink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Planned {
    /// The folders to create, each after the one holding it, with their sources.
    pub(super) directories: Vec<(PathBuf, PathBuf)>,
    /// Each with its destination and whether it replaces one.
    pub(super) links: Vec<(SelectedLink, PathBuf, bool)>,
    /// Those a move takes along if it can (`SelectedLink::goes_quietly`), once all the rest
    /// has its name.
    pub(super) quiet: Vec<(SelectedLink, PathBuf, bool)>,
    pub(super) files: Vec<(SelectedFile, PathBuf, bool)>,
    /// The links that enter or leave an archive.
    pub(super) archived: Vec<ArchivedLink>,
}

impl Planned {
    pub(super) fn len(&self) -> usize {
        let links = self.links.len() + self.quiet.len() + self.archived.len();
        self.directories.len() + links + self.files.len()
    }

    /// The folder planned as `folder` is called `renamed`: what it is to hold follows.
    pub(super) fn renamed(&mut self, folder: &Path, renamed: &Path) {
        let directories = self.directories.iter_mut().map(|(_, place)| place);
        let links = self.links.iter_mut().chain(&mut self.quiet);
        let links = links.map(|(_, place, _)| place);
        let files = self.files.iter_mut().map(|(_, place, _)| place);
        let archived = self.archived.iter_mut().map(|link| &mut link.destination);
        for place in directories.chain(links).chain(files).chain(archived) {
            follow(place, folder, renamed);
        }
    }

    /// Asks about the folder `source`, whose destination was refused. Left out, it takes with
    /// it all it was to hold, and its source keeps everything.
    pub(super) fn directory_refused(
        &mut self,
        op: &Arc<Mutex<FileOperation>>,
        failures: &Failures,
        (source, destination): (&Path, &Path),
        refusal: Refusal,
        change: Option<ProtectedChange<'_>>,
        source_directories: &mut SourceDirectories,
    ) -> Result<Next, String> {
        let apart = |path: &Path| !path.starts_with(source);
        let others = op.lock().unwrap().sources.len() > 1
            || self.files.iter().any(|(file, ..)| apart(file.path()))
            || self.links.iter().any(|(link, ..)| apart(link.path()))
            || self
                .directories
                .iter()
                .any(|(folder, _)| apart(folder) && !source.starts_with(folder));
        let cause = refusal.message.clone();
        let next = failures.decide(
            Failure {
                step: step(op),
                source,
                destination,
                reading: false,
                size: 0,
                others,
                refusal,
                change,
            },
            &|| false,
        )?;
        if next == Next::Again {
            return Ok(next);
        }
        source_directories.forget(source);
        let count =
            |it: &Self| it.files.len() + it.links.len() + it.quiet.len() + it.archived.len();
        let items = count(self);
        let bytes = self.files.iter().map(|(file, ..)| file.size).sum::<u64>();
        self.files.retain(|(file, ..)| apart(file.path()));
        self.links.retain(|(link, ..)| apart(link.path()));
        self.quiet.retain(|(link, ..)| apart(link.path()));
        self.archived.retain(|link| apart(link.path()));
        let bytes = bytes - self.files.iter().map(|(file, ..)| file.size).sum::<u64>();
        let mut operation = op.lock().unwrap();
        let listed = operation.left_out_with(source, &cause);
        let gone = items - count(self) + listed;
        // Counted as one, instead of all it was to hold.
        operation.total_files = operation.total_files + 1 - gone;
        operation.discount(bytes);
        // Nor is their room promised any more.
        operation.promises.begin(bytes);
        Ok(next)
    }
}

/// What the transfer does to its items.
pub(super) fn step(op: &Arc<Mutex<FileOperation>>) -> FailedStep {
    match op.lock().unwrap().op_type {
        FileOpType::Move => FailedStep::Move,
        _ => FailedStep::Copy,
    }
}
