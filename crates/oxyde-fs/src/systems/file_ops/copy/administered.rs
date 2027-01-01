//! The files that go where only an administrator may put them. The administrator copies them in
//! batches, from sources held here; each copy is then read back and compared with the user's
//! rights, and only what is found right is kept, takes the place of another, or costs a source.
//! Done by the operation's own thread before the others work: the user is asked once.
use super::super::agreement::lost;
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::{FileOperation, FileOperationManager};
use super::planned::step;
use super::worker::{MoveBatch, Transferred, WaitingMove};
use crate::models::content::CopiedContent;
use crate::platform::{
    platform, Administrator, AdministratorError, BatchControl, BatchOutcome, DirectoryAttributes,
    ProtectedChange, ProtectedCopy,
};
use crate::systems::administered_partial::{Begun, Partial};
use crate::systems::copied_source::CopiedSource;
use crate::systems::copy_durability::Pending;
use crate::systems::copy_output::{random_suffix, temporary_name};
use crate::systems::copy_stages::{CopyStages, Scope};
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_copy::{check_replacement, CopiedFile};
use crate::systems::given_names::GivenNames;
use crate::systems::path_parents::HeldParents;
use crate::systems::source_selection::SelectedFile;
use crate::systems::staging_journal;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A batch is checked before the next one: little is redone after a stop, and an administrator
/// that has to end the file under way does so at once.
const FILES: usize = 64;
const BYTES: u64 = 16 << 20;

mod kept;
pub(super) use kept::create_link;
use kept::{Brought, Verified};

type PlannedFile = (SelectedFile, PathBuf, bool);

pub(super) struct Inputs<'a> {
    pub(super) op: &'a Arc<Mutex<FileOperation>>,
    pub(super) tree: &'a DestinationTree,
    pub(super) names: &'a GivenNames,
    pub(super) failures: &'a Failures,
    /// What the folders created keep of their sources, by destination.
    pub(super) attributes: &'a HashMap<PathBuf, DirectoryAttributes>,
    pub(super) processed: (&'a Arc<AtomicU64>, &'a Arc<AtomicUsize>),
    pub(super) stages: &'a Arc<CopyStages>,
    pub(super) durability: &'a Pending,
    pub(super) is_move: bool,
}

struct Job {
    file: SelectedFile,
    destination: PathBuf,
    replaces: bool,
    /// The room promised for it is no longer counted.
    begun: bool,
}

/// A file ready to be copied, all held.
struct Ready {
    job: Job,
    source: CopiedSource,
    parents: HeldParents,
    /// The resolved destination.
    place: PathBuf,
    /// Where the copy is written: beside the file it replaces, if any.
    output: PathBuf,
    /// Only an administrator may take the source away.
    closed: bool,
    brought: Option<Brought>,
}

/// Why a file is not at its destination.
struct Refused {
    error: io::Error,
    /// Only its source was concerned.
    reading: bool,
}

impl From<io::Error> for Refused {
    /// Never a missing right, which would have the user asked again for what they agreed to.
    fn from(error: io::Error) -> Self {
        let error = match error.kind() {
            io::ErrorKind::PermissionDenied => {
                io::Error::other(AdministratorError::Refused(error.to_string()))
            }
            _ => error,
        };
        Self {
            error,
            reading: false,
        }
    }
}

impl FileOperationManager {
    /// Copies the files whose folder only takes them from an administrator, and returns the
    /// others.
    pub(super) fn copy_closed_files(
        inputs: Inputs<'_>,
        files: Vec<PlannedFile>,
    ) -> Result<Vec<PlannedFile>, String> {
        if !inputs.failures.may_administer() || files.is_empty() {
            return Ok(files);
        }
        let own: std::collections::HashSet<PathBuf> = {
            let created = inputs.op.lock().unwrap().created_dirs.clone();
            let agreement = inputs.failures.agreement();
            let own = created.into_iter();
            own.filter(|folder| !agreement.created(folder)).collect()
        };
        let mut closed = VecDeque::new();
        let mut open = Vec::with_capacity(files.len());
        for (file, destination, replaces) in files {
            let folder = destination.parent().unwrap_or(Path::new(""));
            // What the user just created takes what they put there.
            if !own.contains(folder) && inputs.failures.closed(ProtectedChange::AddFile { folder })
            {
                closed.push_back(Job {
                    file,
                    destination,
                    replaces,
                    begun: false,
                });
            } else {
                open.push((file, destination, replaces));
            }
        }
        if !closed.is_empty() {
            let _stages = Scope::enter(Some(inputs.stages.clone()));
            Stage {
                control: Arc::default(),
                moves: MoveBatch::new(inputs.durability.another()),
                meter: Mutex::new(Meter::default()),
                inputs,
            }
            .run(closed)?;
        }
        Ok(open)
    }
}

/// What the speed is computed from.
struct Meter {
    bytes: u64,
    at: Instant,
    samples: VecDeque<u64>,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            bytes: 0,
            at: Instant::now(),
            samples: VecDeque::new(),
        }
    }
}

struct Stage<'a> {
    inputs: Inputs<'a>,
    /// The batch under way.
    control: Arc<BatchControl>,
    moves: MoveBatch,
    meter: Mutex<Meter>,
}

impl Stage<'_> {
    fn run(mut self, mut waiting: VecDeque<Job>) -> Result<(), String> {
        let copied = self.copy_all(&mut waiting);
        // Copies already kept still lose their source, stopped or not.
        let finished = self.finish_moves();
        copied.and(finished)
    }

    fn copy_all(&mut self, waiting: &mut VecDeque<Job>) -> Result<(), String> {
        while let Some(side) = self.agreed(waiting)? {
            let mut batch = Vec::new();
            let mut bytes = 0;
            let mut asked = None;
            while let Some(job) = waiting.pop_front() {
                if !batch.is_empty() && (batch.len() >= FILES || bytes + job.file.size > BYTES) {
                    waiting.push_front(job);
                    break;
                }
                self.checkpoint()?;
                bytes += job.file.size;
                match self.prepare(job)? {
                    Ok(ready) => batch.push(ready),
                    // Those held before it go first: nothing is held during a question.
                    Err(refused) => {
                        asked = Some(refused);
                        break;
                    }
                }
            }
            self.copy(&*side, batch, waiting)?;
            if let Some((job, Refused { error, reading })) = asked {
                self.refused(job, error, reading, waiting)?;
            }
        }
        Ok(())
    }

    fn checkpoint(&self) -> Result<(), String> {
        FileOperationManager::archive_checkpoint(self.inputs.op)
    }

    /// The administrator for the next file, whose question it is. None when no file is left.
    fn agreed(
        &mut self,
        waiting: &mut VecDeque<Job>,
    ) -> Result<Option<Arc<dyn Administrator>>, String> {
        loop {
            self.checkpoint()?;
            let Some(job) = waiting.pop_front() else {
                return Ok(None);
            };
            let folder = job.destination.parent().unwrap_or(Path::new(""));
            let side = self
                .inputs
                .failures
                .administrator(ProtectedChange::AddFile { folder });
            if side.is_some() {
                waiting.push_front(job);
                return Ok(side);
            }
            self.refused(job, io::ErrorKind::PermissionDenied.into(), false, waiting)?;
        }
    }

    /// Asks about `job`, which comes next again or is left out.
    fn refused(
        &mut self,
        job: Job,
        error: io::Error,
        reading: bool,
        waiting: &mut VecDeque<Job>,
    ) -> Result<(), String> {
        let inputs = &self.inputs;
        let source = job.file.path();
        if !reading {
            let place = (source, job.destination.as_path());
            if let Some(next) =
                FileOperationManager::another_name(inputs.op, inputs.names, place, &error)
            {
                waiting.push_front(Job {
                    destination: next,
                    ..job
                });
                return Ok(());
            }
        }
        if inputs.failures.will_wait(&error) {
            // A wait for the user holds no copy whose source still has to go.
            self.finish_moves()?;
        }
        let inputs = &self.inputs;
        let folder = job.destination.parent().unwrap_or(Path::new(""));
        let message = match error.kind() {
            io::ErrorKind::PermissionDenied => "error_access_denied".into(),
            io::ErrorKind::StorageFull => "error_disk_full".into(),
            _ => format!("Cannot copy {source:?} to {:?}: {error}", job.destination),
        };
        self.show();
        let failure = Failure {
            step: step(inputs.op),
            source,
            destination: &job.destination,
            reading,
            size: job.file.size,
            others: inputs.failures.several(),
            refusal: Refusal::new(error, message),
            change: (!reading).then_some(ProtectedChange::AddFile { folder }),
        };
        if inputs.failures.decide(failure, &|| false)? == Next::Again {
            let file = job.file.again();
            let mut operation = inputs.op.lock().unwrap();
            operation.resized(job.file.size, file.size);
            drop(operation);
            waiting.push_front(Job { file, ..job });
        } else if !job.begun {
            inputs.op.lock().unwrap().promises.begin(job.file.size);
        }
        Ok(())
    }

    /// Holds all that the copy of `job` needs, or gives it back with why it cannot.
    fn prepare(&self, mut job: Job) -> Result<Result<Ready, (Job, Refused)>, String> {
        let op = self.inputs.op;
        {
            let mut locked = op.lock().unwrap();
            locked.item_started(job.file.path());
            locked.current_file = Some(job.file.path().to_string_lossy().into_owned());
            if !std::mem::replace(&mut job.begun, true) {
                locked.promises.begin(job.file.size);
            }
        }
        let parents = self
            .inputs
            .tree
            .file_parents(
                &job.destination,
                &mut || FileOperationManager::archive_checkpoint(op).map_err(io::Error::other),
                &mut |created| {
                    FileOperationManager::record_created_copy_directory(
                        op,
                        self.inputs.tree,
                        created,
                        self.inputs.is_move,
                    )
                },
            )
            .map_err(|error| format!("Cannot hold destination {:?}: {error}", job.destination))?;
        match self.hold(&job, &parents) {
            Ok((source, brought, place, output, closed)) => Ok(Ok(Ready {
                job,
                source,
                parents,
                place,
                output,
                closed,
                brought,
            })),
            Err(refused) => Ok(Err((job, refused))),
        }
    }

    fn hold(
        &self,
        job: &Job,
        parents: &HeldParents,
    ) -> Result<(CopiedSource, Option<Brought>, PathBuf, PathBuf, bool), Refused> {
        let reading = |error| Refused {
            error,
            reading: true,
        };
        let change = ProtectedChange::Remove {
            item: job.file.path(),
        };
        let closed = self.inputs.is_move && self.inputs.failures.closed(change);
        if self.inputs.is_move && !closed {
            // Refused before its copy, which would be left beside it.
            let source = CopiedSource::open_selected(&job.file).map_err(reading)?;
            if let Some(error) = source.stays() {
                return Err(reading(error));
            }
        }
        let source = CopiedSource::open_to_read(&job.file).map_err(reading)?;
        let place = parents.resolved_path(&job.destination)?;
        let output = if job.replaces {
            check_replacement(parents.directory(), &place)?;
            let name = place.file_name().unwrap_or_default();
            place.with_file_name(temporary_name(name, &random_suffix()))
        } else {
            match platform().track_source_item(parents.directory(), &place) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
                Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
            }
            place.clone()
        };
        let away = cfg!(target_os = "windows") && platform().on_network(source.file());
        let brought = away.then(|| self.bring(&source)).transpose();
        Ok((source, brought.map_err(reading)?, place, output, closed))
    }

    /// Waits out a pause. An error once cancelled.
    fn going(&self) -> io::Result<()> {
        self.checkpoint()
            .map_err(|message| io::Error::new(io::ErrorKind::Interrupted, message))
    }

    /// Copies `batch`, then keeps, replaces or removes each copy as it is found.
    fn copy(
        &mut self,
        side: &dyn Administrator,
        batch: Vec<Ready>,
        waiting: &mut VecDeque<Job>,
    ) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut files = Vec::with_capacity(batch.len());
        let mut folders = HashMap::new();
        let modes = self.inputs.op.lock().unwrap().extracted_modes.clone();
        for ready in &batch {
            let source = match &ready.brought {
                Some(brought) => brought.path.clone(),
                None => ready.source.path().to_path_buf(),
            };
            let file = ready.source.file().try_clone();
            files.push(ProtectedCopy {
                source,
                file: Arc::new(file.map_err(|error| error.to_string())?),
                private: self.private(&ready.job.destination),
                mode: modes.get(ready.job.file.path()).copied(),
                path: ready.output.clone(),
            });
            folders.insert(ready.output.clone(), ready.parents.shared_directory());
        }
        let (cancel, pause) = {
            let operation = self.inputs.op.lock().unwrap();
            (operation.cancel_flag.clone(), operation.pause_flag.clone())
        };
        let begun = Begun::default();
        self.control = Arc::new(BatchControl {
            cancel,
            pause,
            bytes: AtomicU64::new(0),
            begun: Some(begun.told(folders)),
        });
        let started = std::time::SystemTime::now();
        let outcomes = self.watched(|control| side.copy_files(files, control));
        // Counted again as each copy is kept.
        let cancelled = self.control.cancelled();
        self.control = Arc::default();
        let mut outcomes = outcomes.into_iter();
        let mut left = VecDeque::new();
        let mut asked = None;
        let mut unnamed = Vec::new();
        let mut failed = Ok(());
        let mut reached = false;
        for ready in batch {
            let outcome = outcomes.next().unwrap_or(BatchOutcome::NotReached);
            let noted = begun.take(&ready.output);
            reached |= !matches!(outcome, BatchOutcome::NotReached);
            if failed.is_err() && !matches!(outcome, BatchOutcome::Done(_)) {
                continue;
            }
            match outcome {
                BatchOutcome::Done(made) => {
                    match self.settle(side, ready, &made, noted, failed.is_err()) {
                        Ok(()) => {}
                        Err(refused) => {
                            let (job, refused) = *refused;
                            if self.checkpoint().is_err() {
                                failed = Err("Operation cancelled".to_string());
                            } else if let Some((job, _)) = asked.replace((job, refused)) {
                                left.push_back(job);
                            }
                        }
                    }
                }
                // It may be there: each is told, and nothing under its name is touched.
                BatchOutcome::Failed(error @ AdministratorError::Unnamed(_)) => {
                    unnamed.push((ready.job, io::Error::other(error)));
                }
                BatchOutcome::Failed(error) => {
                    let agreement = self.inputs.failures.agreement();
                    let error = agreement.refusal(error);
                    let job = ready.job;
                    if lost(&error) {
                        agreement.left(Partial::left_since(&ready.parents, &ready.output, started));
                    }
                    if cancelled {
                        failed = Err("Operation cancelled".to_string());
                    } else {
                        // Forgotten, unless it is what a power cut or a crash would leave.
                        drop(noted);
                        if let Some((job, _)) = asked.replace((job, error.into())) {
                            left.push_back(job);
                        }
                    }
                }
                BatchOutcome::NotReached => left.push_back(ready.job),
            }
        }
        if !reached && failed.is_ok() && !left.is_empty() && !cancelled {
            // Nothing was tried and nobody says why: asked about rather than tried for ever.
            let job = left.pop_front().expect("a file is left");
            let error = io::Error::other("The administrator made no copy");
            asked = Some((job, error.into()));
        }
        while let Some(job) = left.pop_back() {
            waiting.push_front(job);
        }
        self.show();
        failed?;
        if cancelled {
            return self.checkpoint();
        }
        for (job, error) in unnamed {
            self.refused(job, error, false, waiting)?;
        }
        if let Some((job, Refused { error, reading })) = asked {
            self.refused(job, error, reading, waiting)?;
        }
        if self.moves.full() {
            self.finish_moves()?;
        }
        Ok(())
    }

    /// Checks the copy `made` of `ready`, then keeps it, over the file it replaces if any.
    /// Otherwise, or once `stopped`, it is removed and its file given back.
    fn settle(
        &mut self,
        side: &dyn Administrator,
        ready: Ready,
        made: &Path,
        noted: Option<staging_journal::Entry>,
        stopped: bool,
    ) -> Result<(), Box<(Job, Refused)>> {
        let kept = self.keep(side, &ready, made, stopped);
        drop(noted);
        let Ready {
            job,
            mut source,
            parents,
            place,
            closed,
            ..
        } = ready;
        let Verified {
            file,
            hash,
            source: read,
            ..
        } = match kept {
            Ok(verified) => verified,
            Err(refused) => return Err(Box::new((job, refused))),
        };
        let is_move = self.inputs.is_move;
        let output = CopiedFile {
            file,
            content: CopiedContent::Hash(hash),
            source: None,
            path: place,
            _parents: parents,
        };
        FileOperationManager::record_copy(
            self.inputs.op,
            (job.file.path(), &job.destination),
            &output,
            Transferred {
                is_move,
                replaces: job.replaces,
                deferred: false,
            },
        );
        if !self
            .inputs
            .op
            .lock()
            .unwrap()
            .archive_path_mappings
            .is_empty()
        {
            crate::systems::archive_recovery::published(self.inputs.tree.path());
        }
        let (bytes, files) = self.inputs.processed;
        bytes.fetch_add(job.file.size, Ordering::Relaxed);
        if is_move {
            source.read_beside_copy(read);
            self.moves.push(WaitingMove {
                source: job.file.path().to_path_buf(),
                destination: job.destination,
                held: source,
                output,
                closed,
                gone: false,
                name_owed: false,
            });
        } else {
            files.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Whether `destination` is in the copy of a folder that others may not look into, whose
    /// own rights only come once it is full.
    fn private(&self, destination: &Path) -> bool {
        let closed = |attributes: &DirectoryAttributes| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                attributes.metadata.mode() & 0o005 != 0o005
            }
            #[cfg(not(unix))]
            {
                let _ = attributes;
                false
            }
        };
        let folders = destination.ancestors().skip(1);
        folders
            .take_while(|folder| *folder != self.inputs.tree.path())
            .filter_map(|folder| self.inputs.attributes.get(folder))
            .any(closed)
    }

    fn finish_moves(&mut self) -> Result<(), String> {
        let op = self.inputs.op;
        let (cancel, pause) = {
            let operation = op.lock().unwrap();
            (operation.cancel_flag.clone(), operation.pause_flag.clone())
        };
        FileOperationManager::finish_moves(
            &mut self.moves,
            self.inputs.tree,
            op,
            self.inputs.processed.1,
            // A copy already kept completes its move, stopped or not.
            &|| {
                while pause.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Ok(())
            },
            self.inputs.failures,
            &|| cancel.load(Ordering::Relaxed),
        )
    }

    /// Runs `work` on the batch under way, its progress shown meanwhile.
    fn watched<R>(&self, work: impl FnOnce(&Arc<BatchControl>) -> R) -> R {
        let (op, processed) = (self.inputs.op, self.inputs.processed);
        let (control, meter) = (&self.control, &self.meter);
        std::thread::scope(|scope| {
            let (done, ended) = std::sync::mpsc::channel::<()>();
            scope.spawn(move || {
                while ended.recv_timeout(Duration::from_millis(100))
                    == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                {
                    emit(op, processed, control, meter);
                }
            });
            let result = work(control);
            drop(done);
            result
        })
    }

    fn show(&self) {
        emit(
            self.inputs.op,
            self.inputs.processed,
            &self.control,
            &self.meter,
        );
    }
}

fn emit(
    op: &Arc<Mutex<FileOperation>>,
    (bytes, files): (&Arc<AtomicU64>, &Arc<AtomicUsize>),
    control: &BatchControl,
    meter: &Mutex<Meter>,
) {
    let mut meter = meter.lock().unwrap_or_else(|error| error.into_inner());
    let Meter {
        bytes: last,
        at,
        samples,
    } = &mut *meter;
    let written = bytes.load(Ordering::Relaxed) + control.bytes.load(Ordering::Relaxed);
    let written = Arc::new(AtomicU64::new(written));
    FileOperationManager::emit_progress(op, &written, files, last, at, samples);
}
