//! Plain data exchanged with the native UI-thread drag session.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDropEffect {
    #[default]
    None,
    Copy,
    Move,
    /// The target links to the items: a shortcut, or a program pinned to the taskbar.
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDropPhase {
    Enter,
    Over,
    Leave,
    Drop,
}

pub struct NativeFileDrop {
    pub phase: FileDropPhase,
    /// Captured once at Enter; later events refer to that same selection.
    pub paths: Vec<String>,
    /// Physical client coordinates, including on mixed-DPI desktops.
    pub position: [i32; 2],
    pub control: bool,
    pub shift: bool,
    /// Dragged with the secondary button, as seen while the pointer moved: at Drop, the
    /// button is already released.
    pub secondary: bool,
    pub can_copy: bool,
    pub can_move: bool,
    pub can_link: bool,
    /// At Drop only, for files the source provides as streams instead of paths:
    /// `paths` then name them in a staging folder that does not exist yet.
    pub streamed: Option<StreamedFiles>,
    /// The source provides streams: before the drop, `paths` name no file.
    pub virtual_files: bool,
}

/// Files another application holds only as streams (an Explorer ZIP folder,
/// Outlook attachments and messages). Dropping it unused aborts the transfer.
pub struct StreamedFiles(pub Box<dyn StreamedSource>);

pub trait StreamedSource: Send {
    /// Blocking: writes every file into the staging folder.
    fn extract(self: Box<Self>) -> Result<(Vec<String>, DropStaging), String>;
}

impl StreamedFiles {
    /// Blocking: the top-level items written, and the guard removing them.
    pub fn extract(self) -> Result<(Vec<String>, DropStaging), String> {
        self.0.extract()
    }
}

/// The types a drag offers for a receiver that has the files written where it wants them,
/// as KDE's file manager asks its archive tool.
pub const DRAG_EXTRACTION_TYPES: [&str; 2] = [
    "application/x-kde-ark-dndextract-service",
    "application/x-kde-ark-dndextract-path",
];
/// What the source gives a receiver asking for one of [`DRAG_EXTRACTION_TYPES`].
pub type DragExtraction = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

/// Items dragged out that exist only once written, as archive members: the drag names
/// where they will be, and writes them at a release over another application.
pub struct PromisedFiles {
    /// The items as the application names them, which its own windows take instead.
    pub members: Vec<String>,
    /// Starts writing; `PromisedOutcome::finish` tells what was written.
    pub write: Box<dyn FnOnce(std::rc::Rc<PromisedOutcome>)>,
}

/// What a promised drag waits for, on the interface thread.
#[derive(Default)]
pub struct PromisedOutcome {
    written: std::cell::RefCell<Option<Vec<String>>>,
    abandoned: std::cell::Cell<bool>,
}
impl PromisedOutcome {
    /// What the receiver is given: nothing after a failure or a cancel.
    pub fn finish(&self, paths: Vec<String>) {
        *self.written.borrow_mut() = Some(paths);
    }
    pub fn take(&self) -> Option<Vec<String>> {
        self.written.borrow_mut().take()
    }
    /// Nobody waits for the files any more: writing them stops.
    pub fn abandon(&self) {
        self.abandoned.set(true);
    }
    pub fn abandoned(&self) -> bool {
        self.abandoned.get()
    }
}

/// Staging folders are kept for slow receivers, then removed by a later drag, as long as
/// they still hold what Oxyde wrote there.
const STALE_STAGING: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The end of the name of the file, beside a staging, that says what it was given.
const RECORD: &str = ".record";

/// What a staging holds once written, in a file beside it. The file is locked while Oxyde
/// writes or reads the staging; empty, nothing of the staging was given to anyone yet.
pub struct StagingRecord {
    staging: PathBuf,
    file: std::fs::File,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Held {
    path: PathBuf,
    kind: HeldKind,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord)]
enum HeldKind {
    Folder,
    File {
        size: u64,
        modified: Option<std::time::SystemTime>,
    },
    Link(PathBuf),
}

fn record_path(staging: &Path) -> Option<PathBuf> {
    let mut name = staging.file_name()?.to_owned();
    name.push(RECORD);
    Some(staging.with_file_name(name))
}

impl StagingRecord {
    /// Blocking: before anything is written in `staging`.
    pub fn begin(staging: &Path) -> std::io::Result<Self> {
        let path = record_path(staging).ok_or_else(|| std::io::Error::other("No staging name"))?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        Ok(Self {
            staging: staging.to_owned(),
            file,
        })
    }

    /// Blocking: notes what the staging holds, before it is given. Should that fail, no
    /// record is left and no later drag removes the staging.
    pub fn note(&mut self) -> std::io::Result<()> {
        use std::io::{Seek, Write};
        let noted = held(&self.staging)
            .and_then(|held| serde_json::to_vec(&held).map_err(std::io::Error::other));
        let written = noted.and_then(|noted| {
            self.file.set_len(0)?;
            self.file.rewind()?;
            self.file.write_all(&noted)
        });
        if written.is_err() {
            if let Some(path) = record_path(&self.staging) {
                let _ = std::fs::remove_file(path);
            }
        }
        written
    }
}

/// What `folder` holds, links never followed.
fn held(folder: &Path) -> std::io::Result<Vec<Held>> {
    let mut held = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(relative) = folders.pop() {
        for item in std::fs::read_dir(folder.join(&relative))? {
            let item = item?;
            let path = relative.join(item.file_name());
            let metadata = std::fs::symlink_metadata(item.path())?;
            let kind = if metadata.is_symlink() {
                HeldKind::Link(std::fs::read_link(item.path())?)
            } else if metadata.is_dir() {
                folders.push(path.clone());
                HeldKind::Folder
            } else if metadata.is_file() {
                HeldKind::File {
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                }
            } else {
                return Err(std::io::Error::other("A staging holds a special file"));
            };
            held.push(Held { path, kind });
        }
    }
    held.sort();
    Ok(held)
}

/// Blocking: removes the staging folders in `parent` that are old enough, and whose
/// content is still the one written: a receiver may have opened a file there and saved it.
pub fn remove_stale_staging(parent: &Path) {
    let Ok(children) = std::fs::read_dir(parent) else {
        return;
    };
    for child in children.flatten() {
        let path = child.path();
        let name = child.file_name();
        let swept = match name.to_string_lossy().strip_suffix(RECORD) {
            // The record of a staging that is gone.
            Some(staging) if !parent.join(staging).exists() => std::fs::remove_file(&path),
            Some(_) => Ok(()),
            None => sweep(&path),
        };
        if let Err(error) = swept {
            log::debug!("Old staging {path:?} is kept: {error}");
        }
    }
}

/// The rule of the archive cache (`archive_open_cache`): old, unchanged, nothing added,
/// and no file open elsewhere.
fn sweep(staging: &Path) -> std::io::Result<()> {
    use std::io::Read;
    let Some(record) = record_path(staging) else {
        return Ok(());
    };
    // Without a record, nothing tells what was written there.
    let mut file = std::fs::File::open(&record)?;
    let old = file
        .metadata()?
        .modified()?
        .elapsed()
        .is_ok_and(|age| age > STALE_STAGING);
    // Locked: Oxyde is writing or reading it.
    if !old || file.try_lock().is_err() {
        return Ok(());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if bytes.is_empty() {
        return remove_staging(staging);
    }
    let noted: Vec<Held> = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
    let noted: std::collections::BTreeSet<Held> = noted.into_iter().collect();
    let present = held(staging)?;
    if present.iter().any(|entry| !noted.contains(entry)) {
        return Ok(());
    }
    let platform = super::platform();
    // All of them free before any is removed.
    for entry in &present {
        if matches!(entry.kind, HeldKind::File { .. }) {
            platform.open_cache_cleanup(&staging.join(&entry.path), false)?;
        }
    }
    open_to_owner(staging);
    // Sorted, what a folder holds comes after it.
    for entry in present.iter().rev() {
        let path = staging.join(&entry.path);
        match &entry.kind {
            HeldKind::Folder => std::fs::remove_dir(&path)?,
            HeldKind::Link(_) => {
                std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path))?
            }
            HeldKind::File { size, modified } => {
                let file = platform.open_cache_cleanup(&path, false)?;
                platform.confirm_cache_cleanup(&file)?;
                let metadata = file.metadata()?;
                if metadata.len() != *size || metadata.modified().ok() != *modified {
                    return Ok(());
                }
                platform.remove_open_file(&file, &path)?;
            }
        }
    }
    std::fs::remove_dir(staging)?;
    drop(file);
    std::fs::remove_file(record)
}

/// Blocking: removes a staging folder, what it holds and its record, links never
/// followed. For a staging that was given to no one, or that Oxyde alone reads.
pub fn remove_staging(path: &Path) -> std::io::Result<()> {
    open_to_owner(path);
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    match record_path(path).map(std::fs::remove_file) {
        Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// An extraction keeps the permissions of the archive: a folder without the right to
/// write would keep its files.
#[cfg(unix)]
fn open_to_owner(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(metadata) = std::fs::symlink_metadata(folder) else {
        return;
    };
    if !metadata.is_dir() {
        return;
    }
    let mode = metadata.permissions().mode();
    if mode & 0o700 != 0o700 {
        let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode | 0o700));
    }
    for child in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if child.file_type().is_ok_and(|kind| kind.is_dir()) {
            open_to_owner(&child.path());
        }
    }
}

#[cfg(not(unix))]
fn open_to_owner(_: &Path) {}

/// A staging folder that Oxyde alone reads, removed in the background when the guard is
/// dropped.
pub struct DropStaging(PathBuf, Option<StagingRecord>);
impl DropStaging {
    /// Only a directory created by this call may be cleaned up on drop.
    pub fn create(path: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir(&path)?;
        let record = StagingRecord::begin(&path)
            .inspect_err(|error| log::warn!("Cannot record the staging {path:?}: {error}"))
            .ok();
        Ok(Self(path, record))
    }

    /// Blocking: once everything is written, so that a later drop may remove what a crash
    /// leaves.
    pub fn note(&mut self) {
        if let Some(Err(error)) = self.1.as_mut().map(StagingRecord::note) {
            log::warn!("Cannot record the staging {:?}: {error}", self.0);
        }
    }
}

impl Drop for DropStaging {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        // Unlocked before the folder and its record go.
        drop(self.1.take());
        if path.as_os_str().is_empty() {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("drop-staging".into())
            .spawn(move || {
                if let Err(error) = remove_staging(&path) {
                    log::warn!("Cannot remove drop staging {}: {error}", path.display());
                }
            });
    }
}

/// What a native session offers besides the paths, read in the background beforehand.
#[derive(Clone, Default)]
pub struct FileDragItems(pub Option<Vec<u8>>);

pub struct FileDragFeedback {
    pub effect: FileDropEffect,
    /// Release/cancellation ends the preview before a potentially slow native Drop.
    pub dismiss_preview: bool,
    pub finished: bool,
    pub cancelled: bool,
    /// Only an explicitly confirmed unoptimized native move needs source cleanup.
    pub delete_sources: bool,
    /// The target under the pointer draws its own action or refusal beside it (the taskbar).
    pub target_draws_action: bool,
}
