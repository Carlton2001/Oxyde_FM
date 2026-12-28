//! The names a transfer chooses for items that may not have their own: a copy beside its
//! source, or an item the user keeps with the one already there. Advisory as any name of
//! the plan: creation is exclusive, and an item whose name another program took meanwhile
//! takes the next one.
use super::transfer_naming::{Apart, FreeNames};
use crate::platform::FileNameRules;
use crate::utils::portable_path;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Why an item does not take the name it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    BesideSource,
    KeptBoth,
}

#[derive(Clone)]
struct Given {
    /// The name it would have had.
    wanted: PathBuf,
    is_directory: bool,
    reason: Reason,
}

struct Names {
    /// What a copy beside its source is called, in the user's language.
    copy_suffix: String,
    /// How the destination tells names apart.
    rules: FileNameRules,
    /// The names the items of the operation have in each folder, whatever their case.
    planned: HashMap<PathBuf, HashSet<String>>,
    given: HashMap<PathBuf, Given>,
}

/// Shared by the threads of an operation.
#[derive(Clone)]
pub(super) struct GivenNames(Arc<Mutex<Names>>);

/// Whether an item of this computer has this name, a broken link included. A file that took
/// the name of a folder holds none.
pub(super) fn on_disk(path: &Path) -> io::Result<bool> {
    use io::ErrorKind::{NotADirectory, NotFound};
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The path of the item called `name` in the folder of `path`.
fn beside(path: &Path, name: &OsStr) -> PathBuf {
    // A device writes its paths with `/` alone.
    match path.to_str().and_then(portable_path::split) {
        Some((folder, _)) => portable_path::child(&folder, &name.to_string_lossy()).into(),
        None => path.with_file_name(name),
    }
}

fn caseless(name: &OsStr) -> String {
    name.to_string_lossy().to_lowercase()
}

/// Leads `path` to its place in `renamed` when it is `folder`, or in it.
pub(super) fn follow(path: &mut PathBuf, folder: &Path, renamed: &Path) {
    if let Ok(below) = path.strip_prefix(folder) {
        *path = renamed.components().chain(below.components()).collect();
    }
}

impl Names {
    /// One path for all the spellings of `folder`.
    fn folder(&self, folder: &Path) -> PathBuf {
        let key = |part| match part {
            Component::Normal(name) => self.rules.key(name),
            part => part.as_os_str().to_os_string(),
        };
        folder.components().map(key).collect()
    }

    fn plan(&mut self, folder: &Path, names: impl Iterator<Item = OsString>) {
        let known = self.planned.entry(self.folder(folder)).or_default();
        known.extend(names.map(|name| caseless(&name)));
    }

    fn give(
        &mut self,
        given: Given,
        exists: &mut dyn FnMut(&Path) -> io::Result<bool>,
    ) -> io::Result<PathBuf> {
        let suffix = self.copy_suffix.clone();
        let apart = match given.reason {
            Reason::BesideSource => Apart::Copy(&suffix),
            Reason::KeptBoth => Apart::Number,
        };
        let name = given
            .wanted
            .file_name()
            .ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.folder(given.wanted.parent().unwrap_or(Path::new("")));
        let planned = self.planned.entry(folder).or_default();
        for name in FreeNames::new(name, given.is_directory, apart)? {
            let path = beside(&given.wanted, &name);
            if planned.insert(caseless(&name)) && !exists(&path)? {
                self.given.insert(path.clone(), given);
                #[cfg(test)]
                latecomer::take(&path);
                return Ok(path);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "No available copy name",
        ))
    }
}

impl GivenNames {
    pub(super) fn new(copy_suffix: &str, rules: FileNameRules) -> Self {
        Self(Arc::new(Mutex::new(Names {
            copy_suffix: copy_suffix.into(),
            rules,
            planned: HashMap::new(),
            given: HashMap::new(),
        })))
    }

    /// One path for all the spellings of `folder`.
    pub(super) fn folder(&self, folder: &Path) -> PathBuf {
        self.0.lock().unwrap().folder(folder)
    }

    /// An item of the operation goes to `path`: no other is given this name.
    pub(super) fn plan(&self, path: &Path) {
        if let (Some(folder), Some(name)) = (path.parent(), path.file_name()) {
            self.plan_in(folder, std::iter::once(name.to_os_string()));
        }
    }

    /// Items of the operation go in `folder` under `names`.
    pub(super) fn plan_in(&self, folder: &Path, names: impl Iterator<Item = OsString>) {
        self.0.lock().unwrap().plan(folder, names);
    }

    /// The first free name for the item that would have gone to `wanted`. `exists` tells
    /// the names its folder holds.
    pub(super) fn give(
        &self,
        wanted: &Path,
        is_directory: bool,
        reason: Reason,
        exists: &mut dyn FnMut(&Path) -> io::Result<bool>,
    ) -> io::Result<PathBuf> {
        let given = Given {
            wanted: wanted.to_path_buf(),
            is_directory,
            reason,
        };
        self.0.lock().unwrap().give(given, exists)
    }

    /// Whether the operation chose this name.
    pub(super) fn gave(&self, path: &Path) -> bool {
        self.0.lock().unwrap().given.contains_key(path)
    }

    /// The next name for the item given `path`, that `error` tells another program took
    /// since. None for any other item or error.
    pub(super) fn another(&self, path: &Path, error: &io::Error) -> Option<PathBuf> {
        // Windows only denies access to a file about to take the name of a folder.
        let taken = match error.kind() {
            io::ErrorKind::AlreadyExists => true,
            io::ErrorKind::PermissionDenied => path.is_dir(),
            _ => false,
        };
        if !taken {
            return None;
        }
        let mut names = self.0.lock().unwrap();
        let given = names.given.get(path)?.clone();
        let next = names.give(given, &mut on_disk);
        // Without a next one it stays a name that was given, which nothing merges into.
        let next = next.inspect_err(|error| log::warn!("No name after {path:?}: {error}"));
        let next = next.ok()?;
        log::info!("{path:?} taken meanwhile: {next:?} instead");
        names.given.remove(path);
        Some(next)
    }
}

/// A program that takes names as soon as they are given, for tests.
#[cfg(test)]
pub(super) mod latecomer {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// In each folder, how many names it still takes, with a folder or a file.
    static TAKES: Mutex<Vec<(PathBuf, usize, bool)>> = Mutex::new(Vec::new());

    pub(in crate::systems) fn comes(folder: &Path, names: usize, with_folders: bool) {
        let folder = std::fs::canonicalize(folder).unwrap();
        TAKES.lock().unwrap().push((folder, names, with_folders));
    }

    pub(super) fn take(path: &Path) {
        let mut takes = TAKES.lock().unwrap();
        let known = |(folder, names, _): &&mut (PathBuf, usize, bool)| {
            *names > 0 && path.parent() == Some(folder)
        };
        if let Some((_, names, with_folders)) = takes.iter_mut().find(known) {
            *names -= 1;
            let taken = if *with_folders {
                std::fs::create_dir(path)
            } else {
                std::fs::write(path, "latecomer")
            };
            taken.unwrap();
        }
    }
}

#[cfg(test)]
#[path = "given_names/tests/names.rs"]
mod tests;
