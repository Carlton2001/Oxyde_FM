//! Walks the folders of a search, on several threads where the disk allows it.
//!
//! Folders are read ahead, nearest first, but what they hold leaves in the order a single
//! thread would meet it: the result limit always keeps the same files.
use super::disk_turns::{Disks, CANCELLATION_CHECK, MAX_READERS};
use crate::utils::visibility::{DirectoryAttributes, WalkAttributes};
use std::{
    any::Any,
    borrow::Cow,
    cell::Cell,
    collections::{BTreeMap, HashMap},
    fs::{DirEntry, FileType, Metadata, ReadDir},
    io,
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    thread, vec,
};

/// Children kept from one reading of a folder. The rest of a larger folder is read once the
/// walk reaches it, so that memory does not grow with the size of a folder.
const FOLDER_PART: usize = if cfg!(test) { 16 } else { 4096 };

/// Children read ahead of the walk before its threads pause.
const READ_AHEAD: usize = if cfg!(test) { 32 } else { 8192 };

/// An entry met by a walk. Only its name and its type are known before it is asked more.
pub(super) struct Met<'a> {
    source: Source<'a>,
    file_type: FileType,
    attributes: &'a DirectoryAttributes,
    /// The device its metadata told, where a walk may enter another one.
    device: Cell<Option<u64>>,
}

enum Source<'a> {
    Walked(&'a walkdir::DirEntry),
    Listed(&'a DirEntry),
}

impl<'a> Met<'a> {
    fn new(source: Source<'a>, file_type: FileType, attributes: &'a DirectoryAttributes) -> Self {
        Self {
            source,
            file_type,
            attributes,
            device: Cell::new(None),
        }
    }

    pub(super) fn path(&self) -> PathBuf {
        match self.source {
            Source::Walked(entry) => entry.path().to_path_buf(),
            Source::Listed(entry) => entry.path(),
        }
    }

    pub(super) fn name(&self) -> String {
        let name: Cow<'_, _> = match self.source {
            Source::Walked(entry) => entry.file_name().into(),
            Source::Listed(entry) => entry.file_name().into(),
        };
        match name {
            Cow::Borrowed(name) => name.to_string_lossy().into_owned(),
            Cow::Owned(name) => name
                .into_string()
                .unwrap_or_else(|name| name.to_string_lossy().into_owned()),
        }
    }

    pub(super) fn file_type(&self) -> FileType {
        self.file_type
    }

    /// Outside Windows, each call is a system call.
    pub(super) fn metadata(&self) -> io::Result<Metadata> {
        #[cfg(test)]
        super::METADATA_READS.lock().unwrap().push(self.path());
        let metadata = match self.source {
            Source::Walked(entry) => entry.metadata()?,
            Source::Listed(entry) => entry.metadata()?,
        };
        self.device.set(device(&metadata));
        Ok(metadata)
    }

    /// Whether it is hidden, then a system one, where its name is enough to tell.
    pub(super) fn flags_of_name(&self, name: &str) -> Option<(bool, bool, bool)> {
        self.attributes.of_name(name)
    }

    pub(super) fn flags(&self, metadata: &Metadata, name: &str) -> (bool, bool, bool) {
        self.attributes.of(metadata, name)
    }
}

/// The device holding a file. Windows tells none: its walks enter no other volume, a folder
/// where one is mounted being a link.
pub(super) fn device(metadata: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    return Some(std::os::unix::fs::MetadataExt::dev(metadata));
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// What a search makes of an entry.
pub(super) struct Seen<T> {
    pub(super) item: Option<T>,
    /// Whether the walk goes on inside, for a folder.
    pub(super) enter: bool,
}

/// Judges an entry, from any thread of the walk.
pub(super) type Examine<'a, T> = &'a (dyn Fn(&Met<'_>) -> Seen<T> + Sync);

pub(super) enum Step<T> {
    Item(T),
    /// Nothing to tell yet: the caller checks the cancellation, which alone ends nothing here,
    /// looks at the rest of its work and asks again.
    Nothing,
    Done,
}

pub(super) enum Walk<'a, T> {
    Alone(Alone<'a, T>),
    Ahead(Ahead<'a, T>),
}

impl<T> Walk<'_, T> {
    /// Fails when the searched folder itself cannot be read.
    pub(super) fn next(&mut self) -> Result<Step<T>, String> {
        match self {
            Self::Alone(walk) => walk.next(),
            Self::Ahead(walk) => walk.next(),
        }
    }
}

/// Tells the threads to stop however the search ends, a panic included.
struct Finish<'a, T>(&'a Shared<'a, T>);

impl<T> Drop for Finish<'_, T> {
    fn drop(&mut self) {
        // Set under the lock: a thread about to wait for a folder sees it, or is woken.
        let _state = self.0.state();
        self.0.finished.store(true, Ordering::Relaxed);
        self.0.work.notify_all();
    }
}

/// Runs `search` over the entries under `root`, links not followed. An internal solid-state
/// disk is read by several threads, any other by this one alone. No thread outlives the call.
pub(super) fn with_walk<T: Send, R>(
    root: &Path,
    recursive: bool,
    disks: &Disks,
    cancellation: &AtomicBool,
    examine: Examine<'_, T>,
    search: impl FnOnce(&mut Walk<'_, T>) -> R,
) -> R {
    let threads = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_READERS);
    if !recursive || threads == 1 || !disks.reads_several() {
        let depth = if recursive { usize::MAX } else { 1 };
        return search(&mut Walk::Alone(Alone {
            entries: walkdir::WalkDir::new(root)
                .follow_links(false)
                .max_depth(depth)
                .into_iter(),
            attributes: WalkAttributes::default(),
            examine,
        }));
    }
    let shared = Shared {
        disks,
        cancellation,
        finished: AtomicBool::new(false),
        examine,
        state: Mutex::new(State {
            waiting: BTreeMap::new(),
            read: HashMap::new(),
            kept: 0,
        }),
        work: Condvar::new(),
        listed: Condvar::new(),
    };
    thread::scope(|scope| {
        let _finish = Finish(&shared);
        for _ in 0..threads {
            scope.spawn(|| shared.work());
        }
        search(&mut Walk::Ahead(Ahead {
            shared: &shared,
            root: Some(root),
            entering: None,
            open: Vec::new(),
        }))
    })
}

/// One folder after the other, in the thread of the search.
pub(super) struct Alone<'a, T> {
    entries: walkdir::IntoIter,
    attributes: WalkAttributes,
    examine: Examine<'a, T>,
}

impl<T> Alone<'_, T> {
    fn next(&mut self) -> Result<Step<T>, String> {
        let entry = match self.entries.next() {
            None => return Ok(Step::Done),
            Some(Err(error)) if error.depth() == 0 => return Err(error.to_string()),
            Some(Err(_)) => return Ok(Step::Nothing),
            Some(Ok(entry)) if entry.depth() == 0 => return Ok(Step::Nothing),
            Some(Ok(entry)) => entry,
        };
        let attributes = self.attributes.around(entry.path());
        let source = Source::Walked(&entry);
        let seen = (self.examine)(&Met::new(source, entry.file_type(), attributes));
        if entry.file_type().is_dir() && !seen.enter {
            self.entries.skip_current_dir();
        }
        Ok(seen.item.map_or(Step::Nothing, Step::Item))
    }
}

/// Where a folder comes in the walk: its rank among its siblings, after those of the folders
/// around it. The order of places is the order of the walk.
type Place = Vec<u32>;

struct Folder {
    path: PathBuf,
    device: Option<u64>,
    /// Whether its disk takes several readers. Only the thread of the search reads another,
    /// such as a hard disk mounted under the searched folder.
    several: bool,
}

/// An entry the walk stops at: something found, a folder to enter, or both.
struct Child<T> {
    item: Option<T>,
    folder: Option<(u32, Arc<Folder>)>,
}

/// What one reading of a folder gave.
struct Part<T> {
    children: Vec<Child<T>>,
    rest: Option<Rest>,
}

/// A folder read halfway.
struct Rest {
    entries: ReadDir,
    /// Loaded for the first entry: an empty folder needs none.
    attributes: Option<DirectoryAttributes>,
    /// Folders met so far.
    folders: u32,
}

type Reading<T> = thread::Result<io::Result<Part<T>>>;

struct State<T> {
    /// Folders nobody reads yet.
    waiting: BTreeMap<Place, Arc<Folder>>,
    /// Folders read before the walk reached them.
    read: HashMap<Place, Reading<T>>,
    /// Children of the folders in `read`.
    kept: usize,
}

struct Shared<'a, T> {
    disks: &'a Disks,
    cancellation: &'a AtomicBool,
    /// Set once nobody takes entries any more.
    finished: AtomicBool,
    examine: Examine<'a, T>,
    state: Mutex<State<T>>,
    /// A folder waits, room was made, or the walk is over.
    work: Condvar,
    /// A folder has been read.
    listed: Condvar,
}

impl<T> Shared<'_, T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ended(&self) -> bool {
        self.cancellation.load(Ordering::Relaxed) || self.finished.load(Ordering::Relaxed)
    }

    /// Reads folders ahead until the walk is over.
    fn work(&self) {
        while let Some((place, folder)) = self.next_folder() {
            let reading = catch_unwind(AssertUnwindSafe(|| self.read(&folder, None)));
            let mut state = self.state();
            if let Ok(Ok(part)) = &reading {
                state.kept += part.children.len();
                self.wait_for_reading(&mut state, &place, part);
            }
            state.read.insert(place, reading);
            self.listed.notify_one();
        }
    }

    /// The nearest folder of the walk that nobody reads, `None` once the walk is over.
    fn next_folder(&self) -> Option<(Place, Arc<Folder>)> {
        let mut state = self.state();
        loop {
            if self.ended() {
                return None;
            }
            if state.kept < READ_AHEAD {
                if let Some(next) = state.waiting.pop_first() {
                    return Some(next);
                }
            }
            state = self
                .work
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Hands the folders of a part to the threads.
    fn wait_for_reading(&self, state: &mut State<T>, place: &Place, part: &Part<T>) {
        let before = state.waiting.len();
        for (rank, folder) in part
            .children
            .iter()
            .filter_map(|child| child.folder.as_ref())
        {
            if folder.several {
                state.waiting.insert(inside(place, *rank), folder.clone());
            }
        }
        if state.waiting.len() > before {
            self.work.notify_all();
        }
    }

    /// Reads a folder from its start, or the rest of it.
    fn read(&self, folder: &Folder, rest: Option<Rest>) -> io::Result<Part<T>> {
        let mut rest = match rest {
            Some(rest) => rest,
            None => Rest {
                entries: std::fs::read_dir(&folder.path)?,
                attributes: None,
                folders: 0,
            },
        };
        let mut children = Vec::new();
        while children.len() < FOLDER_PART {
            // A folder that fails halfway gives what it could; nobody waits for the entries
            // of a walk that is over.
            let entry = match rest.entries.next() {
                Some(Ok(entry)) if !self.ended() => entry,
                _ => {
                    return Ok(Part {
                        children,
                        rest: None,
                    })
                }
            };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let attributes = rest
                .attributes
                .get_or_insert_with(|| DirectoryAttributes::load(&folder.path));
            let met = Met::new(Source::Listed(&entry), file_type, attributes);
            let seen = (self.examine)(&met);
            let inner = (file_type.is_dir() && seen.enter).then(|| {
                let (path, device) = (entry.path(), met.device.get());
                let several = if device == folder.device {
                    folder.several
                } else {
                    self.disks.folder_takes_several(&path)
                };
                rest.folders += 1;
                let inner = Folder {
                    path,
                    device,
                    several,
                };
                (rest.folders, Arc::new(inner))
            });
            if seen.item.is_some() || inner.is_some() {
                children.push(Child {
                    item: seen.item,
                    folder: inner,
                });
            }
        }
        Ok(Part {
            children,
            rest: Some(rest),
        })
    }

    /// What `folder` holds, read here when no thread took it. `None` while one reads it.
    fn enter(&self, place: &Place, folder: &Folder) -> Option<io::Result<Part<T>>> {
        if folder.several {
            let mut state = self.state();
            if let Some(reading) = state.read.remove(place) {
                // A panic ends the whole search, as it does without threads.
                let reading: Result<_, Box<dyn Any + Send>> = reading;
                let part = reading.unwrap_or_else(|panic| resume_unwind(panic));
                if let Ok(part) = &part {
                    let paused = state.kept >= READ_AHEAD;
                    state.kept -= part.children.len();
                    if paused && state.kept < READ_AHEAD {
                        self.work.notify_all();
                    }
                }
                return Some(part);
            }
            if state.waiting.remove(place).is_none() {
                let _ = self.listed.wait_timeout(state, CANCELLATION_CHECK);
                return None;
            }
        }
        Some(self.read_here(place, folder, None))
    }

    /// Reads in the thread of the search.
    fn read_here(&self, place: &Place, folder: &Folder, rest: Option<Rest>) -> io::Result<Part<T>> {
        let part = self.read(folder, rest)?;
        self.wait_for_reading(&mut self.state(), place, &part);
        Ok(part)
    }
}

fn inside(place: &Place, rank: u32) -> Place {
    let mut inner = Vec::with_capacity(place.len() + 1);
    inner.extend_from_slice(place);
    inner.push(rank);
    inner
}

/// The thread of the search, over folders that others read ahead of it.
pub(super) struct Ahead<'a, T> {
    shared: &'a Shared<'a, T>,
    /// The searched folder, until it is read.
    root: Option<&'a Path>,
    /// The folder whose entries come next.
    entering: Option<(Place, Arc<Folder>)>,
    /// The folders being walked, each inside the one before.
    open: Vec<Open<T>>,
}

struct Open<T> {
    place: Place,
    folder: Arc<Folder>,
    children: vec::IntoIter<Child<T>>,
    rest: Option<Rest>,
}

impl<T> Ahead<'_, T> {
    fn next(&mut self) -> Result<Step<T>, String> {
        if let Some(root) = self.root.take() {
            return self.start(root);
        }
        if let Some((place, folder)) = self.entering.take() {
            match self.shared.enter(&place, &folder) {
                None => self.entering = Some((place, folder)),
                Some(Ok(part)) => self.open(place, folder, part),
                // A folder that cannot be read holds no result.
                Some(Err(_)) => {}
            }
            return Ok(Step::Nothing);
        }
        while let Some(open) = self.open.last_mut() {
            let Some(child) = open.children.next() else {
                let Some(rest) = open.rest.take() else {
                    self.open.pop();
                    continue;
                };
                if let Ok(part) = self.shared.read_here(&open.place, &open.folder, Some(rest)) {
                    open.children = part.children.into_iter();
                    open.rest = part.rest;
                }
                return Ok(Step::Nothing);
            };
            let enters = child.folder.is_some();
            self.entering = child
                .folder
                .map(|(rank, folder)| (inside(&open.place, rank), folder));
            if let Some(item) = child.item {
                return Ok(Step::Item(item));
            }
            if enters {
                return Ok(Step::Nothing);
            }
        }
        Ok(Step::Done)
    }

    fn start(&mut self, root: &Path) -> Result<Step<T>, String> {
        let metadata = std::fs::metadata(root);
        // A file holds nothing to search.
        if metadata.as_ref().is_ok_and(|root| !root.is_dir()) {
            return Ok(Step::Done);
        }
        let folder = Folder {
            path: root.to_path_buf(),
            device: metadata.ok().as_ref().and_then(device),
            several: true,
        };
        let place = Place::new();
        let part = self
            .shared
            .read_here(&place, &folder, None)
            .map_err(|error| format!("{}: {error}", root.display()))?;
        self.open(place, Arc::new(folder), part);
        Ok(Step::Nothing)
    }

    fn open(&mut self, place: Place, folder: Arc<Folder>, part: Part<T>) {
        self.open.push(Open {
            place,
            folder,
            children: part.children.into_iter(),
            rest: part.rest,
        });
    }
}

#[cfg(test)]
#[path = "tests/walk.rs"]
mod tests;
