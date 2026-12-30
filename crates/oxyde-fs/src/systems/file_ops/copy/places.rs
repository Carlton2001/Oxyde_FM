//! Where the items of a transfer go: under their name, over the item that has it, or under a
//! free one when the user keeps both or when another item of the transfer has their name. A
//! folder with a free name takes all it holds there, where nothing is taken. Folders of one name
//! merge, not those that only get one where their names are refused.
use super::super::decisions::{Decisions, Taken};
use super::super::{FileOperation, FileOperationManager};
use super::destinations::Destinations;
use crate::systems::given_names::{on_disk, GivenNames, Reason};
use crate::systems::transfer_naming::target_in;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// All that goes in one transfer.
pub(super) struct Batch<'a> {
    pub(super) op: &'a Arc<Mutex<FileOperation>>,
    pub(super) names: &'a GivenNames,
    pub(super) decisions: &'a Decisions<'a>,
    /// The places its items have taken so far.
    taken: RefCell<Destinations<'a>>,
    /// Each source with where its name leads.
    roots: Vec<(PathBuf, PathBuf)>,
    /// The folders whose incoming names are known.
    listed: RefCell<HashSet<PathBuf>>,
    /// The name that the folder first led to each place has at its source.
    named: RefCell<HashMap<PathBuf, OsString>>,
}

impl<'a> Batch<'a> {
    pub(super) fn new(
        op: &'a Arc<Mutex<FileOperation>>,
        names: &'a GivenNames,
        decisions: &'a Decisions<'a>,
        places: Destinations<'a>,
        roots: Vec<(PathBuf, PathBuf)>,
    ) -> Self {
        // For the free names to avoid them all.
        for (_, destination) in &roots {
            names.plan(destination);
        }
        Self {
            op,
            names,
            decisions,
            taken: RefCell::new(places),
            roots,
            listed: RefCell::default(),
            named: RefCell::default(),
        }
    }

    /// The folders of the destination on another volume than its own. No folder stays open.
    pub(super) fn mounted(self) -> Vec<PathBuf> {
        self.taken.into_inner().mounted
    }

    /// Takes `place` for an item. False when another one of the transfer has it.
    fn take(&self, place: &Path, is_directory: bool) -> Result<bool, String> {
        let checkpoint =
            &mut || FileOperationManager::archive_checkpoint(self.op).map_err(io::Error::other);
        let mut places = self.taken.borrow_mut();
        let taken = places.take(place, is_directory, checkpoint);
        taken.map_err(|error| error.to_string())
    }

    /// Takes `place` for a folder called `name` at its source. False also when a folder of
    /// another name has it: `a:b` and `a?b` are two, where both would be `a_b`.
    fn take_folder(&self, place: &Path, name: &OsStr) -> Result<bool, String> {
        if !self.take(place, true)? {
            return Ok(false);
        }
        let key = |name: &OsStr| self.names.folder(Path::new(name)).into_os_string();
        let mut named = self.named.borrow_mut();
        let first = named.entry(self.names.folder(place));
        Ok(*first.or_insert_with(|| key(name)) == key(name))
    }

    /// Takes a free name beside `place` for `source`.
    fn beside(&self, source: &Path, place: &Path, is_directory: bool) -> Result<PathBuf, String> {
        self.list_beside(source, place);
        loop {
            let given = self
                .names
                .give(place, is_directory, Reason::KeptBoth, &mut on_disk)
                .map_err(|error| format!("Cannot name {source:?} beside {place:?}: {error}"))?;
            if self.take(&given, is_directory)? {
                return Ok(given);
            }
        }
    }

    /// Reads the names the operation brings in the folder of `destination`, where `source`,
    /// below a selected folder, is about to take a free one.
    fn list_beside(&self, source: &Path, destination: &Path) {
        let (Some(from), Some(to)) = (source.parent(), destination.parent()) else {
            return;
        };
        if !self.listed.borrow_mut().insert(self.names.folder(to)) {
            return;
        }
        let selected = self.roots.iter().find(|(root, _)| from.starts_with(root));
        let below = selected.and_then(|(root, to)| Some((from.strip_prefix(root).ok()?, to)));
        let Some((below, merged)) = below else {
            return;
        };
        // Folders of one name selected in several places merge into one.
        let merged = self.names.folder(merged);
        let roots = self.roots.iter();
        for (root, _) in roots.filter(|(_, to)| self.names.folder(to) == merged) {
            let entries = std::fs::read_dir(root.join(below)).into_iter().flatten();
            let names = entries.map_while(Result::ok).filter_map(|entry| {
                let place = target_in(to, &entry.file_name());
                place.file_name().map(ToOwned::to_owned)
            });
            self.names.plan_in(to, names);
        }
    }
}

/// What becomes of a folder.
pub(super) enum Folder {
    Goes(PathBuf),
    /// It stays, but some of what it holds goes in this one.
    Opened(PathBuf),
    Left,
}

/// Where a selected source and all it holds go.
pub(super) struct Places<'a, 'b> {
    batch: &'a Batch<'b>,
    source: &'a Path,
    /// What the source is called, in the trash too.
    name: OsString,
    destination: PathBuf,
    /// Its name is its own: nothing is taken below.
    fresh: bool,
    /// The folders below that took a free name.
    renamed: HashMap<PathBuf, PathBuf>,
}

impl<'a, 'b> Places<'a, 'b> {
    pub(super) fn new(
        batch: &'a Batch<'b>,
        source: &'a Path,
        name: OsString,
        destination: PathBuf,
        fresh: bool,
    ) -> Self {
        Self {
            batch,
            source,
            name,
            destination,
            fresh,
            renamed: HashMap::new(),
        }
    }

    /// Where the source itself goes.
    pub(super) fn destination(&self) -> &Path {
        &self.destination
    }

    /// Whether the source goes with all it holds and shares its place with nothing, unless
    /// `shared` tells that another source has its name.
    pub(super) fn whole(&self, shared: bool) -> bool {
        self.fresh || (!shared && self.batch.decisions.whole(self.source))
    }

    /// Where `path`, which `source` holds, goes before any conflict, and whether its folder
    /// is new.
    fn place(&self, path: &Path) -> Result<(PathBuf, bool), String> {
        let renamed = path
            .ancestors()
            .take_while(|_| !self.renamed.is_empty())
            .find_map(|folder| self.renamed.get_key_value(folder));
        let (from, to, fresh) = match renamed {
            Some((from, to)) => (from.as_path(), to, true),
            None => (self.source, &self.destination, self.fresh),
        };
        let relative = path.strip_prefix(from).map_err(|error| error.to_string())?;
        let place = relative
            .iter()
            .fold(to.clone(), |folder, name| target_in(&folder, name));
        Ok((place, fresh))
    }

    pub(super) fn of(&self, path: &Path) -> Result<PathBuf, String> {
        self.place(path).map(|(place, _)| place)
    }

    /// What becomes of `path`, and the place its name leads to.
    fn taken(&self, path: &Path, is_directory: bool) -> Result<(Taken, PathBuf), String> {
        let (place, fresh) = self.place(path)?;
        if fresh {
            return Ok((Taken::Free, place));
        }
        // A broken link occupies the name too: never publish blindly onto it.
        let existing = place.symlink_metadata().ok().map(|found| found.is_dir());
        let taken = self.batch.decisions.taken(path, is_directory, existing);
        Ok((taken.map_err(|error| error.to_string())?, place))
    }

    /// Takes `place` for `path`, or a free name beside it: when `both` are kept, or when
    /// another item of the transfer has it.
    fn take(
        &mut self,
        path: &Path,
        place: PathBuf,
        is_directory: bool,
        both: bool,
    ) -> Result<PathBuf, String> {
        if !both {
            let taken = if !is_directory {
                self.batch.take(&place, false)?
            } else if path == self.source {
                self.batch.take_folder(&place, &self.name)?
            } else {
                let name = path.file_name().unwrap_or_default();
                self.batch.take_folder(&place, name)?
            };
            if taken {
                return Ok(place);
            }
            self.batch.op.lock().unwrap().numbered(path);
        }
        let given = self.batch.beside(path, &place, is_directory)?;
        if path == self.source {
            self.destination = given.clone();
            self.fresh = true;
        } else if is_directory {
            self.renamed.insert(path.to_path_buf(), given.clone());
        }
        Ok(given)
    }

    /// Where the folder `path` goes.
    pub(super) fn folder(&mut self, path: &Path) -> Result<Folder, String> {
        let (taken, place) = self.taken(path, true)?;
        Ok(match taken {
            Taken::Skip => Folder::Left,
            Taken::Open => Folder::Opened(place),
            taken => Folder::Goes(self.take(path, place, true, taken == Taken::KeepBoth)?),
        })
    }

    /// Where the file or the link `path` goes, and whether it replaces the item that has its
    /// name. None when it is skipped.
    pub(super) fn item(&mut self, path: &Path) -> Result<Option<(PathBuf, bool)>, String> {
        let (taken, place) = self.taken(path, false)?;
        let replaces = matches!(taken, Taken::Replace | Taken::Clash);
        if matches!(taken, Taken::Skip | Taken::Open) {
            return Ok(None);
        }
        let given = self.take(path, place.clone(), false, taken == Taken::KeepBoth)?;
        let replaces = replaces && given == place;
        Ok(Some((given, replaces)))
    }
}

impl FileOperationManager {
    /// The next name for `source`, whose creation at `destination` met `error`: another
    /// program took the name it was given. None when it was to have this very name.
    pub(in crate::systems::file_ops) fn another_name(
        op: &Arc<Mutex<FileOperation>>,
        names: &GivenNames,
        (source, destination): (&Path, &Path),
        error: &io::Error,
    ) -> Option<PathBuf> {
        let next = names.another(destination, error)?;
        op.lock().unwrap().item_goes_to(source, next.clone());
        Some(next)
    }
}
