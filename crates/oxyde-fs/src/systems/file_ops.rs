use crate::models::ConflictAction;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{Notify, Semaphore};
use uuid::Uuid;

#[cfg(test)]
use crate::platform::platform;
use crate::platform::{follow_turbo_priority, RestoreNormalPriority, ThreadPriority};

mod agreement;
pub mod archives;
mod asking;
mod checking;
mod copy;
mod decisions;
mod delete;
mod device_conversion;
mod effect_check;
mod effects;
mod execution;
mod failures;
mod format;
mod idle_workers;
mod new_folder;
pub(crate) mod portable;
mod promises;
mod questions;
mod scheduler;
mod space;
mod summaries;
pub use crate::systems::copy_stages::CopyStage;
pub use asking::{Asking, FailedMember};
pub(crate) use checking::leaves_folders;
pub use copy::with_copy_workers_for_benchmark;
pub use effect_check::EffectCheck;
pub use questions::{FailedItem, FailedStep, FailureAnswer};
pub(crate) use space::room_to_move;
pub use space::Announced;
pub use summaries::{OperationDetail, OperationProgress, OperationSummary, Verification};
pub(crate) mod history_redo;
pub use history_redo::RedoCopyPanel;
mod item_outcomes;
mod left_out;
pub use item_outcomes::{ItemOutcome, ItemStates, OperationItems};
mod overview;
pub use overview::compare_names;
mod retry;

/// Half-second speed samples kept: the 61 the graph draws while it scrolls, and
/// the 4 before them its first points average with.
const SPEED_HISTORY_LIMIT: usize = 65;
const FILE_OPS_LOG_TARGET: &str = module_path!();

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum OpStatus {
    Queued,
    Calculating,
    Running,
    Paused,
    Cancelled,
    Completed,
    Error(String),
    // Note: WaitingForConflictResolution was removed — conflicts are resolved before the operation starts
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FileOpType {
    Copy,
    Move,
    Delete,
    Trash, // Move to recycle bin
    Compress,
    Extract,
    /// A folder created inside an archive, which rewrites the archive.
    NewFolder,
    /// A removable volume formatted from Oxyde's Format window.
    Format,
}

#[derive(Debug, Clone)]
pub struct FileOperation {
    pub item_outcomes: HashMap<PathBuf, ItemOutcome>,
    item_progress: HashMap<PathBuf, item_outcomes::ItemProgress>,
    /// Planned destination root of each source, to find the root holding a path by its ancestors.
    item_destinations: HashMap<PathBuf, PathBuf>,
    item_tracking_atomic: bool,
    pub id: String,
    pub sequence: u64,
    pub op_type: FileOpType,
    pub sources: Vec<PathBuf>,
    /// The folder holding every source, when they share one.
    pub source_parent: Option<PathBuf>,
    /// The first sources in natural name order, for previews.
    pub first_sources: Vec<PathBuf>,
    pub destination: Option<PathBuf>, // None for Delete/Trash
    /// The destination as asked: an extraction or a compression replaces `destination`
    /// with the name it took.
    requested_destination: Option<PathBuf>,
    pub status: OpStatus,
    pub total_bytes: u64,
    pub processed_bytes: u64,
    pub total_files: usize,
    pub processed_files: usize,
    /// The items found so far while it looks for all there is to do.
    examined: Arc<std::sync::atomic::AtomicUsize>,
    pub current_file: Option<String>,
    pub bytes_per_second: u64,
    pub speed_history: Vec<u64>,
    /// Speed samples recorded since the start, those dropped from the history
    /// included: the graph scrolls by one at each.
    pub speed_samples: u64,
    pub duration_ms: Option<u64>,
    /// What the copy workers do to secure the data, and how much they read back.
    copy_stages: Arc<crate::systems::copy_stages::CopyStages>,
    /// The bytes a copy reads back: its own, and a move's sources. Zero when the
    /// operation does not verify by bytes.
    verification_total: u64,
    started_at: Option<std::time::Instant>,
    paused_since: Option<std::time::Instant>,
    paused_total: std::time::Duration,
    /// When a transfer last moved forward.
    progressed_at: Option<std::time::Instant>,
    speed_sample_at: Option<std::time::Instant>,
    speed_sample_bytes: u64,
    pub compression_quality: String,
    pub archive_qualities: HashMap<String, String>,
    /// What the archive side needs to encrypt: the password of a new archive, or of the
    /// original during its rebuild. Opaque to the engine.
    pub archive_context: archives::ArchiveContext,
    pub copy_name_suffix: String,
    archive_path_mappings: Vec<(PathBuf, PathBuf)>,
    /// What an archive gave in a private folder, and this archive.
    extracted: Option<(PathBuf, PathBuf)>,
    /// The permissions this archive gives, for the copies of the items that have others there.
    extracted_modes: Arc<HashMap<PathBuf, u32>>,
    /// Where what goes in a private folder is then copied.
    brought_into: Option<PathBuf>,
    archive_publication_finished: bool,
    /// The archives found to give a name twice, which are decoded again.
    archives_repeating_names: Vec<PathBuf>,
    /// The links that the views of a transfer hold.
    archive_links: Option<Arc<dyn archives::ArchiveViewLinks>>,
    /// The folders that a transfer brings into a view, or that take items there, with their
    /// places.
    pub view_folders: Vec<(PathBuf, PathBuf)>,
    /// The names a new folder tries, in order.
    folder_names: Option<new_folder::FolderNames>,
    /// The temporary views of archives a transfer lends its copy, by root.
    #[cfg(all(target_os = "windows", not(test)))]
    archive_owned_roots: Vec<(PathBuf, Arc<dyn archives::ArchiveViewGuard>)>,
    #[cfg(all(target_os = "windows", not(test)))]
    archive_cleanup_error: Option<String>,
    pub turbo: bool,
    pub resolutions: Option<HashMap<String, ConflictAction>>,
    pub created_files: Vec<PathBuf>,
    pub created_dirs: Vec<PathBuf>,
    pub overwritten_files: Vec<PathBuf>,
    pub moved_files: Vec<(PathBuf, PathBuf)>,
    moved_directory_identities: Vec<(
        PathBuf,
        crate::models::transaction::HistoryDirectoryIdentity,
    )>,
    moved_file_identities: Vec<(PathBuf, crate::models::transaction::HistoryMoveIdentity)>,
    trash_metadata_backups: Vec<PathBuf>,
    deleted_items: Vec<crate::models::transaction::HistoryDeletedItem>,
    /// Something meant for the Trash went for good instead, as the user agreed.
    deleted_for_good: bool,
    pub moved_dirs: Vec<(PathBuf, PathBuf)>,
    pub copied_files: Vec<(PathBuf, PathBuf)>,
    pub copied_file_hashes: Vec<(PathBuf, String)>,
    shared_copies: Vec<crate::models::content::SharedCopy>,
    copied_file_identities: Vec<(PathBuf, crate::models::transaction::HistoryFileIdentity)>,
    copied_directory_identities: Vec<(
        PathBuf,
        crate::models::transaction::HistoryDirectoryIdentity,
    )>,
    created_links: Vec<crate::models::transaction::HistoryLink>,
    moved_links: Vec<crate::models::transaction::HistoryLink>,
    left_links: Vec<crate::models::transaction::HistoryLink>,
    directory_attributes: Vec<(PathBuf, crate::platform::DirectoryAttributes)>,
    renamed_dirs: Vec<crate::models::transaction::HistoryRenamedDirectory>,
    // Internal execution state.
    pub cancel_flag: Arc<AtomicBool>,
    pub pause_flag: Arc<AtomicBool>,
    pub turbo_flag: Arc<AtomicBool>,
    resume_requested: bool,
    execution_started: bool,
    /// Only looks for its conflicts: no scheduler resumes it.
    checking: bool,
    /// Asks about the items that fail, when somebody answers.
    questions: Arc<questions::Questions>,
    /// The administrator it acts as where the user may not write, once they agreed.
    agreement: Arc<agreement::Agreement>,
    /// What the transfer went on without.
    left_out: left_out::LeftOut,
    /// The links and special files of an archive that were not created, and why.
    pub archived_left: Vec<(String, crate::models::error::MemberLeft)>,
    /// Its files came from an archive whose end, which proves them, is damaged or missing.
    pub archive_unverified: bool,
    /// Stopped or failed, it leaves some of them where it had copied them.
    kept_unverified: bool,
    /// For a retry or a drag out, the folder each source goes in, from the destination.
    folders: HashMap<PathBuf, PathBuf>,
    /// Writes for a drag to another application, into no place of the user's.
    for_drag: bool,
    /// A copy the user did not ask for as such, which Undo leaves alone.
    unrecorded: bool,
    /// The copy of a Redo, which runs in place of a transfer.
    redo_copy: Option<history_redo::RedoCopy>,
    /// What a format writes, for `FileOpType::Format`.
    volume_format: Option<Arc<crate::commands::volume_format::FormatRequest>>,
    promises: promises::Promises,
    /// Asked before its effects.
    effect_check: Option<EffectCheck>,
}

impl FileOperation {
    /// Only meaningful on the live operation. Snapshots omit undo metadata.
    #[cfg(all(windows, feature = "test-support"))]
    #[doc(hidden)]
    pub fn has_trash_metadata_backups(&self) -> bool {
        !self.trash_metadata_backups.is_empty()
    }

    fn display_current_file(&self) -> Option<String> {
        let path = self.current_file.as_ref()?;
        Some(self.shown(Path::new(path)).to_string_lossy().into_owned())
    }

    /// `path` as the user knows it: in its archive, when it is in a private folder of Oxyde.
    fn shown(&self, path: &Path) -> PathBuf {
        let mappings = self.archive_path_mappings.iter().chain(&self.extracted);
        let mut inside = mappings.filter_map(|(root, archive)| {
            let relative = path.strip_prefix(root).ok()?;
            Some(archive.iter().chain(relative).collect())
        });
        inside.next().unwrap_or_else(|| path.to_path_buf())
    }
    fn snapshot(&self) -> Self {
        Self {
            item_outcomes: self.snapshot_item_outcomes(),
            item_progress: HashMap::new(),
            item_destinations: HashMap::new(),
            item_tracking_atomic: self.item_tracking_atomic,
            id: self.id.clone(),
            sequence: self.sequence,
            op_type: self.op_type.clone(),
            sources: self.sources.clone(),
            source_parent: self.source_parent.clone(),
            first_sources: self.first_sources.clone(),
            destination: self.destination.clone(),
            requested_destination: self.requested_destination.clone(),
            status: self.status.clone(),
            total_bytes: self.total_bytes,
            processed_bytes: self.processed_bytes,
            total_files: self.total_files,
            processed_files: self.processed_files,
            examined: self.examined.clone(),
            current_file: self.display_current_file(),
            bytes_per_second: self.bytes_per_second,
            speed_history: self.speed_history.clone(),
            speed_samples: self.speed_samples,
            duration_ms: self.duration_ms,
            copy_stages: self.copy_stages.clone(),
            verification_total: self.verification_total,
            started_at: self.started_at,
            paused_since: self.paused_since,
            paused_total: self.paused_total,
            progressed_at: self.progressed_at,
            speed_sample_at: None,
            speed_sample_bytes: 0,
            compression_quality: self.compression_quality.clone(),
            archive_qualities: self.archive_qualities.clone(),
            archive_context: self.archive_context.clone(),
            copy_name_suffix: self.copy_name_suffix.clone(),
            archive_path_mappings: self.archive_path_mappings.clone(),
            extracted: self.extracted.clone(),
            extracted_modes: Default::default(),
            brought_into: None,
            archive_publication_finished: self.archive_publication_finished,
            archives_repeating_names: Vec::new(),
            archive_links: None,
            view_folders: Vec::new(),
            folder_names: None,
            #[cfg(all(target_os = "windows", not(test)))]
            archive_owned_roots: Vec::new(),
            #[cfg(all(target_os = "windows", not(test)))]
            archive_cleanup_error: None,
            turbo: self.turbo,
            resolutions: None,
            created_files: Vec::new(),
            created_dirs: Vec::new(),
            overwritten_files: Vec::new(),
            moved_files: Vec::new(),
            moved_directory_identities: Vec::new(),
            moved_file_identities: Vec::new(),
            trash_metadata_backups: Vec::new(),
            deleted_items: Vec::new(),
            deleted_for_good: false,
            moved_dirs: Vec::new(),
            copied_files: Vec::new(),
            copied_file_hashes: Vec::new(),
            shared_copies: Vec::new(),
            copied_file_identities: Vec::new(),
            copied_directory_identities: Vec::new(),
            created_links: Vec::new(),
            moved_links: Vec::new(),
            left_links: Vec::new(),
            directory_attributes: Vec::new(),
            renamed_dirs: Vec::new(),
            cancel_flag: self.cancel_flag.clone(),
            pause_flag: self.pause_flag.clone(),
            turbo_flag: self.turbo_flag.clone(),
            resume_requested: self.resume_requested,
            execution_started: self.execution_started,
            checking: self.checking,
            questions: self.questions.clone(),
            agreement: self.agreement.clone(),
            left_out: Default::default(),
            archived_left: Vec::new(),
            archive_unverified: false,
            kept_unverified: false,
            folders: HashMap::new(),
            for_drag: self.for_drag,
            unrecorded: self.unrecorded,
            redo_copy: None,
            volume_format: self.volume_format.clone(),
            promises: Default::default(),
            effect_check: None,
        }
    }

    pub fn new(
        op_type: FileOpType,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Self {
        // The interface gives the text of names that are not valid Unicode.
        let decoded = |path: PathBuf| match crate::utils::path_text::decoded(&path) {
            std::borrow::Cow::Owned(decoded) => decoded,
            std::borrow::Cow::Borrowed(_) => path,
        };
        let sources: Vec<_> = sources.into_iter().map(decoded).collect();
        let destination = destination.map(decoded);
        Self {
            item_progress: sources
                .iter()
                .cloned()
                .map(|path| (path, Default::default()))
                .collect(),
            item_destinations: HashMap::new(),
            item_outcomes: HashMap::new(),
            item_tracking_atomic: false,
            id: Uuid::new_v4().to_string(),
            sequence: 0,
            op_type,
            source_parent: overview::common_parent(&sources),
            first_sources: overview::first_by_name(&sources, overview::PREVIEW_LEN),
            sources,
            requested_destination: destination.clone(),
            destination,
            status: OpStatus::Queued,
            total_bytes: 0,
            processed_bytes: 0,
            total_files: 0,
            processed_files: 0,
            examined: Default::default(),
            current_file: None,
            bytes_per_second: 0,
            speed_history: Vec::new(),
            speed_samples: 0,
            duration_ms: None,
            copy_stages: Default::default(),
            verification_total: 0,
            started_at: None,
            paused_since: None,
            paused_total: std::time::Duration::ZERO,
            progressed_at: None,
            speed_sample_at: None,
            speed_sample_bytes: 0,
            compression_quality: "normal".into(),
            archive_qualities: HashMap::new(),
            archive_context: Default::default(),
            copy_name_suffix: "Copie".into(),
            archive_path_mappings: Vec::new(),
            extracted: None,
            extracted_modes: Default::default(),
            brought_into: None,
            archive_publication_finished: false,
            archives_repeating_names: Vec::new(),
            archive_links: None,
            view_folders: Vec::new(),
            folder_names: None,
            #[cfg(all(target_os = "windows", not(test)))]
            archive_owned_roots: Vec::new(),
            #[cfg(all(target_os = "windows", not(test)))]
            archive_cleanup_error: None,
            turbo: false,
            resolutions,
            created_files: Vec::new(),
            created_dirs: Vec::new(),
            overwritten_files: Vec::new(),
            moved_files: Vec::new(),
            moved_directory_identities: Vec::new(),
            moved_file_identities: Vec::new(),
            trash_metadata_backups: Vec::new(),
            deleted_items: Vec::new(),
            deleted_for_good: false,
            moved_dirs: Vec::new(),
            copied_files: Vec::new(),
            copied_file_hashes: Vec::new(),
            shared_copies: Vec::new(),
            copied_file_identities: Vec::new(),
            copied_directory_identities: Vec::new(),
            created_links: Vec::new(),
            moved_links: Vec::new(),
            left_links: Vec::new(),
            directory_attributes: Vec::new(),
            renamed_dirs: Vec::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            turbo_flag: Arc::new(AtomicBool::new(false)),
            resume_requested: false,
            execution_started: false,
            checking: false,
            questions: Default::default(),
            agreement: Default::default(),
            left_out: Default::default(),
            archived_left: Vec::new(),
            archive_unverified: false,
            kept_unverified: false,
            folders: HashMap::new(),
            for_drag: false,
            unrecorded: false,
            redo_copy: None,
            volume_format: None,
            promises: Default::default(),
            effect_check: None,
        }
    }

    fn record_speed(&mut self, bytes_per_second: u64) {
        if self.speed_history.len() == SPEED_HISTORY_LIMIT {
            self.speed_history.remove(0);
        }
        self.speed_history.push(bytes_per_second);
        self.speed_samples += 1;
    }

    /// Shows the temporary views of archives at their paths in the archives: each root,
    /// with the archive it stands for.
    pub fn set_archive_path_mappings(&mut self, mappings: Vec<(PathBuf, PathBuf)>) {
        self.archive_path_mappings = mappings;
    }

    /// Lends a transfer's copy the links of the views it works in.
    pub fn set_archive_view_links(&mut self, links: Arc<dyn archives::ArchiveViewLinks>) {
        self.archive_links = Some(links);
    }

    /// Lends a transfer's copy the temporary views of archives it works in, by root.
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn set_archive_view_guards(
        &mut self,
        guards: Vec<(PathBuf, Arc<dyn archives::ArchiveViewGuard>)>,
    ) {
        self.archive_owned_roots = guards;
    }

    /// Writes the files of a drag to another application, each source into its folder of
    /// the destination: nothing is recorded, and no destination is shown.
    pub fn for_drag(mut self, folders: HashMap<PathBuf, PathBuf>) -> Self {
        self.folders = folders;
        self.for_drag = true;
        self.unrecorded()
    }

    /// `sources` are read from `real`, their temporary views: the folders follow.
    pub fn follow_folders(&mut self, sources: &[PathBuf], real: &[PathBuf]) {
        for (source, real) in sources.iter().zip(real) {
            if let Some(folder) = self.folders.get(source).cloned() {
                self.folders.insert(real.clone(), folder);
            }
        }
    }

    /// The item that waits for an answer.
    pub fn failed_item(&self) -> Option<FailedItem> {
        self.questions.shown()
    }

    /// Answers `question`; false when it no longer waits.
    pub fn answer_failure(&self, question: u64, answer: FailureAnswer) -> bool {
        self.questions.answer(question, answer)
    }

    /// Keeps the operation out of the history: a copy made to open a file.
    pub fn unrecorded(mut self) -> Self {
        self.unrecorded = true;
        self
    }

    /// Has `check` decide before the effects: as the operation leaves the queue, where it may
    /// have waited long, then again after a pause and from time to time. Deletions only.
    pub fn checked_before_effects(mut self, check: EffectCheck) -> Self {
        self.effect_check = Some(check);
        self
    }

    /// Asks the user about each item that fails, through `failed_item` and `answer_failure`.
    /// A copy or a move without anybody to answer stops at the first.
    pub fn asking_about_failures(self) -> Self {
        self.questions.attend(true);
        self
    }

    /// Never asks to act as administrator: what the user's rights refuse fails.
    pub fn with_the_users_rights(mut self) -> Self {
        self.agreement = Arc::new(agreement::Agreement::none());
        self
    }

    /// Counts the work again from zero, for a step that reports its bytes afresh.
    pub fn restart_progress(&mut self) {
        self.processed_files = 0;
        self.processed_bytes = 0;
        self.speed_sample_at = Some(std::time::Instant::now());
        self.speed_sample_bytes = 0;
        self.bytes_per_second = 0;
    }

    /// Forgets the effects a transfer recorded at paths of temporary views of archives,
    /// which history cannot reverse. A copy into a real folder keeps what it wrote there
    /// (`keep_written`), for Undo.
    pub fn forget_archive_view_effects(&mut self, keep_written: bool) {
        if !keep_written {
            self.created_files.clear();
            self.created_dirs.clear();
            self.overwritten_files.clear();
            self.copied_file_hashes.clear();
            self.shared_copies.clear();
            self.copied_file_identities.clear();
            self.copied_directory_identities.clear();
            self.created_links.clear();
            self.directory_attributes.clear();
        }
        self.copied_files.clear();
        self.view_folders.clear();
        self.moved_links.clear();
        self.renamed_dirs.clear();
        self.moved_file_identities.clear();
        self.moved_directory_identities.clear();
    }

    /// Keep the displayed setting and the worker's live flag in sync.
    pub fn set_turbo(&mut self, enabled: bool) {
        self.turbo = enabled;
        self.turbo_flag.store(enabled, Ordering::Relaxed);
    }
}

pub struct FileOperationManager {
    operations: Arc<Mutex<HashMap<String, Arc<Mutex<FileOperation>>>>>,
    next_sequence: AtomicU64,
    scheduler: Arc<OperationScheduler>,
}

struct ScheduledOperation {
    operation: Arc<Mutex<FileOperation>>,
    paths: Arc<Vec<String>>,
}

struct OperationScheduler {
    slots: Arc<Semaphore>,
    running_paths: Mutex<HashMap<String, Arc<scheduler::PathSet>>>,
    waiting: Mutex<HashMap<String, ScheduledOperation>>,
    changed: Notify,
}

impl Default for FileOperationManager {
    fn default() -> Self {
        Self {
            operations: Arc::new(Mutex::new(HashMap::new())),
            next_sequence: AtomicU64::new(1),
            scheduler: Arc::new(OperationScheduler {
                slots: Arc::new(Semaphore::new(2)),
                running_paths: Mutex::new(HashMap::new()),
                waiting: Mutex::new(HashMap::new()),
                changed: Notify::new(),
            }),
        }
    }
}

impl FileOperationManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolves at the next change of the queue: an operation queued, parked, cancelled
    /// or ended. Whoever polls operations reads them again then rather than at its next
    /// tick; a change before the first poll is missed, so it keeps its tick.
    pub fn next_change(&self) -> impl std::future::Future<Output = ()> + Send + 'static {
        let scheduler = self.scheduler.clone();
        async move { scheduler.changed.notified().await }
    }

    /// Honour pause, cancellation, priority and any pending view cleanup failure.
    pub fn archive_checkpoint(op: &Arc<Mutex<FileOperation>>) -> Result<(), String> {
        Self::waited_checkpoint(op).map(|_| ())
    }

    /// As `archive_checkpoint`. Whether a pause was waited out.
    fn waited_checkpoint(op: &Arc<Mutex<FileOperation>>) -> Result<bool, String> {
        #[cfg(all(target_os = "windows", not(test)))]
        if let Some(error) = &op.lock().unwrap().archive_cleanup_error {
            return Err(error.clone());
        }
        let (cancel, pause, turbo) = {
            let locked = op.lock().unwrap();
            (
                locked.cancel_flag.clone(),
                locked.pause_flag.clone(),
                locked.turbo_flag.clone(),
            )
        };
        let mut waited = false;
        while pause.load(Ordering::Relaxed) {
            if cancel.load(Ordering::Relaxed) {
                return Err("Operation cancelled".into());
            }
            waited = true;
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("Operation cancelled".into());
        }
        follow_turbo_priority(turbo.load(Ordering::Relaxed), ThreadPriority::Normal);
        Ok(waited)
    }

    /// Report bytes written through the archive service to the shared speed graph.
    pub fn archive_progress(op: &Arc<Mutex<FileOperation>>, bytes: u64) {
        let mut locked = op.lock().unwrap();
        locked.processed_bytes += bytes;
        let now = std::time::Instant::now();
        let previous = locked
            .speed_sample_at
            .unwrap_or_else(|| locked.started_at.unwrap_or(now));
        let elapsed = now.duration_since(previous);
        if elapsed >= std::time::Duration::from_millis(500) {
            let bytes = locked
                .processed_bytes
                .saturating_sub(locked.speed_sample_bytes);
            let current_speed = (bytes as f64 / elapsed.as_secs_f64()) as u64;
            locked.bytes_per_second = current_speed;
            locked.record_speed(current_speed);
            locked.speed_sample_bytes = locked.processed_bytes;
            locked.speed_sample_at = Some(now);
        } else if locked.speed_sample_at.is_none() {
            locked.speed_sample_at = Some(previous);
        }
    }
    /// A late cancellation must not hide an already published result.
    pub fn archive_publication_finished(op: &Arc<Mutex<FileOperation>>) {
        op.lock().unwrap().archive_publication_finished = true;
    }

    fn finish_status(operation: &mut FileOperation, result: OpStatus) {
        let completed = result == OpStatus::Completed
            && (operation.archive_publication_finished
                || (operation.total_files > 0
                    && operation.processed_files == operation.total_files));
        // So must the report of what a transfer that reached its end went without.
        let told = matches!(&result, OpStatus::Error(detail)
            if crate::models::error::ArchiveRecoveryFailure::from_message(detail).is_some()
                || crate::models::error::FilesNotGiven::reported_by(detail)
                || crate::models::error::LastCopyRefusal::from_message(detail).is_some());
        operation.status = if operation.cancel_flag.load(Ordering::Relaxed) && !completed && !told {
            OpStatus::Cancelled
        } else {
            result
        };
    }

    /// A compression run as its operation runs it, by the installed archive operations.
    #[doc(hidden)]
    pub fn perform_compress(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        archives::archive_operations().compress(op, sources, destination)
    }

    /// An extraction run as its operation runs it, by the installed archive operations.
    #[doc(hidden)]
    pub fn perform_extract(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
    ) -> Result<(), String> {
        archives::archive_operations().extract(op, sources, destination)
    }

    pub fn set_turbo(&self, id: &str, enabled: bool) {
        let ops = self.operations.lock().unwrap();
        if let Some(op_arc) = ops.get(id) {
            let mut locked = op_arc.lock().unwrap();
            if !Self::is_final(&locked.status) {
                locked.set_turbo(enabled);
                log::info!(target: "oxyde::copy_timing", "operation_turbo op={} enabled={}", id, enabled);
            }
        }
    }

    fn is_final(status: &OpStatus) -> bool {
        matches!(
            status,
            OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
        )
    }

    pub fn list_operations(&self) -> Vec<FileOperation> {
        let ops = self.operations.lock().unwrap();
        let mut snapshots: Vec<_> = ops
            .values()
            .map(|op| op.lock().unwrap().snapshot())
            .collect();
        snapshots.sort_by_key(|op| op.sequence);
        snapshots
    }

    pub fn dismiss_operation(&self, id: &str) -> bool {
        let mut ops = self.operations.lock().unwrap();
        if ops
            .get(id)
            .is_some_and(|op| Self::is_final(&op.lock().unwrap().status))
        {
            ops.remove(id);
            return true;
        }
        false
    }

    /// Removes all finished operations while preserving active ones.
    pub fn dismiss_finished_operations(&self) -> usize {
        let mut ops = self.operations.lock().unwrap();
        let before = ops.len();
        ops.retain(|_, op| !Self::is_final(&op.lock().unwrap().status));
        before - ops.len()
    }

    pub fn set_paused(&self, id: &str, paused: bool) -> bool {
        let ops = self.operations.lock().unwrap();
        if let Some(op) = ops.get(id) {
            let mut locked = op.lock().unwrap();
            if Self::is_final(&locked.status) {
                return false;
            }
            if paused {
                locked.pause_clock(true);
                locked.pause_flag.store(true, Ordering::Relaxed);
                locked.resume_requested = false;
                locked.status = OpStatus::Paused;
            } else if locked.checking {
                locked.pause_flag.store(false, Ordering::Relaxed);
                locked.status = OpStatus::Calculating;
            } else if locked.pause_flag.load(Ordering::Relaxed)
                || matches!(locked.status, OpStatus::Queued)
            {
                // A launch request is prioritized; only the scheduler can mark it running.
                locked.resume_requested = true;
                locked.status = OpStatus::Queued;
            }
            self.scheduler.changed.notify_waiters();
            return true;
        }
        false
    }

    /// The item operation `id` waits for an answer about.
    pub fn failed_item(&self, id: &str) -> Option<FailedItem> {
        let operations = self.operations.lock().unwrap();
        let operation = operations.get(id)?.lock().unwrap();
        operation.failed_item()
    }

    /// Answers `question` of operation `id`; false when it no longer waits.
    pub fn answer_failure(&self, id: &str, question: u64, answer: FailureAnswer) -> bool {
        let operations = self.operations.lock().unwrap();
        let Some(operation) = operations.get(id) else {
            return false;
        };
        let operation = operation.lock().unwrap();
        operation.answer_failure(question, answer)
    }

    pub fn get_operation(&self, id: &str) -> Option<FileOperation> {
        let ops = self.operations.lock().unwrap();
        ops.get(id).map(|op| op.lock().unwrap().snapshot())
    }

    pub fn cancel_operation(&self, id: &str) -> bool {
        let requested = std::time::Instant::now();
        log::info!(target: "oxyde::delete_timing", "operation_cancel_requested op={}", id);
        let ops = self.operations.lock().unwrap();
        if let Some(op) = ops.get(id) {
            let mut locked_op = op.lock().unwrap();
            if Self::is_final(&locked_op.status) {
                return false;
            }
            locked_op.cancel_flag.store(true, Ordering::Relaxed);
            log::info!(target: "oxyde::delete_timing", "operation_cancel_accepted op={} request_wait_s={:.6}", id, requested.elapsed().as_secs_f64());
            if !locked_op.execution_started {
                locked_op.status = OpStatus::Cancelled;
            }
            self.scheduler.changed.notify_waiters();
            return true;
        }
        false
    }
}

#[cfg(test)]
#[path = "file_ops/tests/mod.rs"]
mod tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "file_ops/tests/same_folder_transfer.rs"]
mod same_folder_transfer_tests;
