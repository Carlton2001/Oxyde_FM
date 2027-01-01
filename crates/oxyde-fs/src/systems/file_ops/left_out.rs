//! What a transfer goes on without, then names. A phone or a camera may fail to give a file,
//! such as a video an iPhone does not manage to convert. Elsewhere, the user skips an item
//! that failed (`failures`).
use super::{FileOpType, FileOperation, OpStatus};
use crate::models::error::{
    FilesNotGiven, COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE, MOVED_COPY_GONE,
};
use crate::systems::given_names::follow;
use crate::systems::source_selection::FoundLink;
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Names kept for the interface; the files beyond are counted.
const NAMED: usize = FilesNotGiven::NAMED;

/// What the failure of one file means for a transfer from a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// The device did not give this file: the others may still come.
    Others,
    /// The device is gone.
    Gone,
    /// The destination is at fault, the copy differs, or the user stopped.
    Stop,
}

/// `answers` asks the device whether it is still there.
pub(super) fn after(error: &io::Error, answers: impl FnOnce() -> bool) -> After {
    let stops = matches!(
        error.kind(),
        ErrorKind::Interrupted
            | ErrorKind::PermissionDenied
            | ErrorKind::ReadOnlyFilesystem
            | ErrorKind::StorageFull
            | ErrorKind::QuotaExceeded
            | ErrorKind::FileTooLarge
            | ErrorKind::AlreadyExists
    );
    let message = error.to_string();
    let ours = [COPY_DIFFERS_FROM_SOURCE, COPY_TARGET_NOT_REPLACEABLE];
    if stops || ours.iter().any(|cause| message.contains(cause)) {
        After::Stop
    } else if error.kind() == ErrorKind::NotConnected || !answers() {
        After::Gone
    } else {
        After::Others
    }
}

/// A phone or a camera, as found while it is plugged in.
pub(super) struct Device {
    root: PathBuf,
    node: Option<PathBuf>,
}

impl Device {
    /// Leaves the failure time to be followed by that of the device.
    const LEAVING: std::time::Duration = std::time::Duration::from_millis(200);

    pub(super) fn holding(path: &Path) -> Option<Self> {
        let node = || crate::platform::platform().device_node(path);
        #[cfg(test)]
        let node = || pretended::node(path).or_else(node);
        Some(Self {
            root: device_root(path)?,
            node: node(),
        })
    }

    pub(super) fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    /// Whether it is still there, asked after a failure.
    pub(super) fn answers(&self) -> bool {
        if let Some(node) = &self.node {
            if node.exists() {
                std::thread::sleep(Self::LEAVING);
            }
            if !node.exists() {
                return false;
            }
        }
        self.root.symlink_metadata().is_ok()
    }
}

/// The folder of the phone or camera holding `path`, there as long as the device is.
pub(super) fn device_root(path: &Path) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(root) = pretended::root(path) {
        return Some(root);
    }
    crate::platform::platform().device_root(path)
}

/// What a transfer went on without.
#[derive(Clone, Debug, Default)]
pub(super) struct LeftOut {
    /// Each file, with the folder it goes in, from the destination.
    pub(super) files: Vec<(PathBuf, PathBuf)>,
    /// Why the first is missing.
    first: String,
    /// The user skipped some of them.
    pub(super) skipped: bool,
    /// Those a retry has nothing to do for: their copy is done and their source could not be
    /// removed, or they cannot be copied at all.
    pub(super) settled: Vec<PathBuf>,
    /// The links a move takes nowhere without a word: they leave with their folder, or stay
    /// in it.
    pub(super) links: Vec<FoundLink>,
    /// Whether the device left before the end: `files` then holds all it did not give.
    pub(super) gone: bool,
}

/// The folder of `target` in which `destination` is, from `target`.
pub(super) fn folder_in<'a>(target: &Path, destination: &'a Path) -> &'a Path {
    destination
        .parent()
        .and_then(|folder| folder.strip_prefix(target).ok())
        .unwrap_or(Path::new(""))
}

impl FileOperation {
    /// Once stopped or failed: that the files it leaves come from a damaged archive. None when
    /// its end tells it, or when it leaves none.
    pub(super) fn kept_unverified(&self) -> Option<FilesNotGiven> {
        let untold = match &self.status {
            OpStatus::Cancelled => true,
            OpStatus::Error(error) => !FilesNotGiven::reported_by(error),
            _ => false,
        };
        (untold && self.kept_unverified).then(|| FilesNotGiven {
            failed: 0,
            total: self.total_files,
            skipped: false,
            names: Vec::new(),
            first: String::new(),
            archived: Vec::new(),
            unverified: true,
        })
    }

    /// Goes on without `source`, planned for `size` bytes, that `cause` kept from being copied
    /// into `folder` of the destination.
    pub(super) fn leave_out(&mut self, source: &Path, folder: &Path, size: u64, cause: String) {
        log::warn!("Left out: {cause}");
        let selected = source
            .ancestors()
            .find(|path| self.item_progress.contains_key(*path))
            .map(Path::to_path_buf);
        if let Some(progress) = selected.and_then(|path| self.item_progress.get_mut(&path)) {
            progress.incomplete();
        }
        self.discount(size);
        if self.left_out.files.is_empty() {
            self.left_out.first = cause;
        }
        self.left_out
            .files
            .push((source.to_path_buf(), folder.to_path_buf()));
    }

    /// Names what was left out as the user knows it, in its archive, once the private folder
    /// it was read from is no longer needed.
    pub fn left_out_of_views(&mut self) {
        let mut left = std::mem::take(&mut self.left_out);
        let files = left.files.iter_mut().map(|(source, _)| source);
        for source in files.chain(&mut left.settled) {
            *source = self.shown(source);
        }
        self.left_out = left;
    }

    /// Whether something was left out.
    pub fn leaves_out(&self) -> bool {
        !self.left_out.files.is_empty()
    }

    /// The sources left out so far.
    pub fn sources_left_out(&self) -> impl Iterator<Item = &Path> {
        self.left_out
            .files
            .iter()
            .map(|(source, _)| source.as_path())
    }

    /// The operation starts again: what it left out is asked about anew.
    pub fn forget_left_out(&mut self) {
        self.left_out = LeftOut::default();
        let items = self.item_progress.values_mut();
        items.for_each(super::item_outcomes::ItemProgress::whole);
    }

    /// `size` bytes of the plan will not be copied nor read back.
    pub fn discount(&mut self, size: u64) {
        self.resized(size, 0);
    }

    /// A file planned for `planned` bytes has `size`.
    pub(super) fn resized(&mut self, planned: u64, size: u64) {
        let reads = if self.op_type == FileOpType::Move {
            2
        } else {
            1
        };
        let resized =
            |total: u64, reads: u64| (total + size * reads).saturating_sub(planned * reads);
        self.total_bytes = resized(self.total_bytes, 1);
        self.verification_total = resized(self.verification_total, reads);
    }

    /// What was left out below `folder`, left out in its turn for `cause`, now counts with it:
    /// a retry takes the folder whole. Returns how many items were listed there.
    pub(super) fn left_out_with(&mut self, folder: &Path, cause: &str) -> usize {
        let below =
            |(source, _): &(PathBuf, PathBuf)| source != folder && source.starts_with(folder);
        let files = &mut self.left_out.files;
        if files.first().is_some_and(below) {
            self.left_out.first = cause.into();
        }
        let listed = files.len();
        files.retain(|file| !below(file));
        listed - files.len()
    }

    /// What was left out below the folder `source` goes with it, to `renamed` instead of
    /// `folder`, both from the destination.
    pub(super) fn left_out_follows(&mut self, source: &Path, folder: &Path, renamed: &Path) {
        for (path, place) in &mut self.left_out.files {
            if path != source && path.starts_with(source) {
                follow(place, folder, renamed);
            }
        }
    }

    /// The copy of `source` is no longer at `destination`: the source, which stays, is left
    /// out.
    pub(super) fn copy_gone(&mut self, source: &Path, destination: &Path, folder: &Path) {
        self.forget_copy(destination);
        let cause = format!("{MOVED_COPY_GONE}: {destination:?}");
        self.leave_out(source, folder, 0, cause);
        self.left_out.skipped = true;
    }

    /// Undo has nothing to look for at `destination`.
    pub(super) fn forget_copy(&mut self, destination: &Path) {
        let kept = |path: &PathBuf| path != destination;
        self.created_files.retain(kept);
        self.copied_files.retain(|(_, path)| kept(path));
        self.copied_file_hashes.retain(|(path, _)| kept(path));
        self.copied_file_identities.retain(|(path, _)| kept(path));
        self.moved_file_identities.retain(|(path, _)| kept(path));
        self.shared_copies.retain(|copy| kept(&copy.path));
    }

    /// The device left: what it had yet to give of `files`, each with its destination in
    /// `target`, is missing too.
    pub(super) fn device_left<'a>(
        &mut self,
        files: impl Iterator<Item = (&'a Path, &'a Path)>,
        target: &Path,
    ) {
        let copied = self.copied_files.iter().map(|(source, _)| source);
        let left = self.left_out.files.iter().map(|(source, _)| source);
        let known: HashSet<&Path> = copied.chain(left).map(PathBuf::as_path).collect();
        let missing: Vec<_> = files
            .filter(|(source, _)| !known.contains(source))
            .map(|(source, to)| (source.to_path_buf(), folder_in(target, to).to_path_buf()))
            .collect();
        self.left_out.files.extend(missing);
        self.left_out.gone = true;
    }

    /// How a transfer that reached its end ends. A file transferred alone keeps its precise
    /// error.
    pub fn without_left_out(&self) -> Result<(), String> {
        let LeftOut {
            files,
            first,
            skipped,
            ..
        } = &self.left_out;
        let archived = &self.archived_left;
        let unverified = self.archive_unverified;
        if files.is_empty() && archived.is_empty() && !unverified {
            return Ok(());
        }
        if self.total_files <= 1 && !skipped && archived.is_empty() && !unverified {
            return Err(first.clone());
        }
        let name = |(source, folder): &(PathBuf, PathBuf)| {
            let name = folder.join(source.file_name().unwrap_or_default());
            name.to_string_lossy().into_owned()
        };
        let mut causes = std::collections::BTreeMap::new();
        for (_, cause) in archived {
            *causes.entry(*cause).or_insert(0) += 1;
        }
        let failed = files.len() + archived.len();
        // An extraction counts what its archive announces, a copy what it copies.
        let total = match self.op_type {
            FileOpType::Extract => self.total_files,
            _ => self.total_files + archived.len(),
        };
        let left = FilesNotGiven {
            failed,
            total: total.max(failed),
            skipped: *skipped,
            names: files
                .iter()
                .map(name)
                .chain(archived.iter().map(|(name, _)| name.clone()))
                .take(NAMED)
                .collect(),
            first: first.clone(),
            archived: causes.into_iter().collect(),
            unverified,
        };
        Err(left.to_string())
    }
}

#[cfg(test)]
#[path = "tests/left_out.rs"]
mod tests;

/// Folders of this computer that a test takes for devices, with the files they fail to give.
#[cfg(test)]
pub(super) mod pretended {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    struct Pretended {
        root: PathBuf,
        refused: Vec<&'static str>,
        /// Whether it passes for a device.
        plugged: bool,
        /// The file during which it is unplugged.
        leaves_at: Option<&'static str>,
    }

    impl Pretended {
        /// A file beside it, for a device found on its port.
        fn node(&self) -> PathBuf {
            self.root.with_extension("node")
        }
    }

    static DEVICES: Mutex<Vec<Pretended>> = Mutex::new(Vec::new());

    /// Plugged in again, `root` refuses only what is given now.
    pub(in crate::systems::file_ops) fn plug(root: &Path, refused: &[&'static str]) {
        let mut devices = DEVICES.lock().unwrap();
        devices.retain(|device| device.root != root);
        devices.push(Pretended {
            root: root.to_path_buf(),
            refused: refused.to_vec(),
            plugged: true,
            leaves_at: None,
        });
    }

    /// Unplugs `root` while it gives `file`. Its folder stays, whose files fail.
    pub(in crate::systems::file_ops) fn leave_at(root: &Path, file: &'static str) {
        let mut devices = DEVICES.lock().unwrap();
        let device = devices.iter_mut().find(|device| device.root == root);
        let device = device.unwrap();
        device.leaves_at = Some(file);
        std::fs::write(device.node(), "").unwrap();
    }

    pub(in crate::systems::file_ops) fn node(path: &Path) -> Option<PathBuf> {
        let devices = DEVICES.lock().unwrap();
        let device = devices
            .iter()
            .find(|device| path.starts_with(&device.root))?;
        Some(device.node()).filter(|node| node.exists())
    }

    /// From here on a folder of this computer, whose files still fail.
    pub(in crate::systems::file_ops) fn unplug(root: &Path) {
        for device in DEVICES.lock().unwrap().iter_mut() {
            device.plugged &= device.root != root;
        }
    }

    pub(in crate::systems::file_ops) fn root(path: &Path) -> Option<PathBuf> {
        let devices = DEVICES.lock().unwrap();
        let device = devices
            .iter()
            .find(|device| device.plugged && path.starts_with(&device.root))?;
        Some(device.root.clone())
    }

    /// What the system answers for a file its device did not give, once `read` partly.
    pub(in crate::systems::file_ops) fn read(path: &Path, bytes: u64) -> std::io::Result<()> {
        let devices = DEVICES.lock().unwrap();
        let refused = devices.iter().any(|device| {
            let leaves = device.leaves_at.is_some_and(|name| path.ends_with(name));
            if leaves && path.starts_with(&device.root) {
                let _ = std::fs::remove_file(device.node());
            }
            let refused = leaves || device.refused.iter().any(|name| path.ends_with(name));
            path.starts_with(&device.root) && refused
        });
        if refused && bytes > 0 {
            return Err(std::io::Error::other("Input/output error"));
        }
        Ok(())
    }
}
