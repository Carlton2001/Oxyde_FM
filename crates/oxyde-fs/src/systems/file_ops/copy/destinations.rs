//! Validate the complete transfer namespace before any destination is created.
//! Directory merges are allowed; files must have distinct publication names.
use crate::systems::path_parents::HeldParents;
use crate::{
    models::error::TransferDestinationCollision,
    platform::{platform, FileIdentity, FileNameRules},
};
use std::{
    collections::HashMap,
    ffi::OsString,
    fs::File,
    io,
    path::{Component, Path, PathBuf},
};

struct Node {
    directory: Option<File>,
    rules: FileNameRules,
    children: HashMap<OsString, usize>,
    file: bool,
}

struct Destinations {
    root: HeldParents,
    nodes: Vec<Node>,
    directories: HashMap<FileIdentity, usize>,
    /// The transfer asks about its failures.
    asks: bool,
}

/// A directory already at its destination.
struct Existing {
    file: File,
    identity: FileIdentity,
    /// As it is written on the volume.
    name: OsString,
    rules: FileNameRules,
}

fn existing_directory(parent: &File, path: &Path) -> io::Result<Option<Existing>> {
    let file = match platform().open_source_directory(parent, path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(Some(Existing {
        identity: platform().file_identity(&file)?,
        name: retained_name(&file, path)?,
        rules: platform().file_name_rules(&file)?,
        file,
    }))
}

/// The name, as it is written on the volume, of what is already at `path`.
fn existing_name(parent: &File, path: &Path) -> io::Result<Option<OsString>> {
    match platform().track_source_item(parent, path) {
        Ok(file) => retained_name(&file, path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn retained_name(file: &File, path: &Path) -> io::Result<OsString> {
    let resolved = platform().retained_file_path(file, path)?;
    let name = resolved.file_name().map(ToOwned::to_owned);
    name.ok_or_else(|| io::Error::other("Retained destination has no name"))
}

fn collision(path: &Path) -> io::Error {
    io::Error::other(TransferDestinationCollision {
        path: path.to_string_lossy().into_owned(),
    })
}

impl Destinations {
    fn new(path: &Path, asks: bool) -> io::Result<Self> {
        let root = HeldParents::new(&path.join(".oxyde-plan-root"))?;
        let directory = root.directory().try_clone()?;
        let rules = platform().file_name_rules(&directory)?;
        let identity = platform().file_identity(&directory)?;
        Ok(Self {
            root,
            nodes: vec![Node {
                directory: Some(directory),
                rules,
                children: HashMap::new(),
                file: false,
            }],
            directories: HashMap::from([(identity, 0)]),
            asks,
        })
    }

    /// One that cannot be opened keeps the name it was given: its creation will fail, and
    /// that is asked about.
    fn known<T>(&self, existing: io::Result<Option<T>>) -> io::Result<Option<T>> {
        existing.or_else(|error| {
            if !self.asks {
                return Err(error);
            }
            log::info!("Destination not checked before its creation: {error}");
            Ok(None)
        })
    }

    fn directory(
        &mut self,
        path: &Path,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<usize> {
        let relative = path
            .strip_prefix(self.root.resolved_directory())
            .map_err(|_| io::Error::other("Planned destination is outside its retained root"))?;
        let mut index = 0;
        let mut current = self.root.resolved_directory().to_path_buf();
        for component in relative.components() {
            checkpoint()?;
            let Component::Normal(name) = component else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid planned destination component",
                ));
            };
            current.push(name);
            let key = self.nodes[index].rules.key(name);
            if let Some(&child) = self.nodes[index].children.get(&key) {
                if self.nodes[child].file {
                    return Err(collision(&current));
                }
                index = child;
                continue;
            }
            let existing = match &self.nodes[index].directory {
                Some(parent) => self.known(existing_directory(parent, &current))?,
                None => None,
            };
            let canonical_key = existing
                .as_ref()
                .map(|existing| self.nodes[index].rules.key(&existing.name));
            let known = existing
                .as_ref()
                .and_then(|existing| self.directories.get(&existing.identity));
            let child = if let Some(&known) = known {
                // Different spellings (including Windows short names) may select
                // the same existing parent. Its children share one namespace.
                known
            } else {
                let child = self.nodes.len();
                let rules = self.nodes[index].rules;
                if let Some(existing) = &existing {
                    self.directories.insert(existing.identity, child);
                }
                self.nodes.push(Node {
                    rules: existing.as_ref().map_or(rules, |existing| existing.rules),
                    directory: existing.map(|existing| existing.file),
                    children: HashMap::new(),
                    file: false,
                });
                child
            };
            self.nodes[index].children.insert(key, child);
            if let Some(key) = canonical_key {
                self.nodes[index].children.insert(key, child);
            }
            index = child;
        }
        Ok(index)
    }

    fn file(
        &mut self,
        path: &Path,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Planned destination has no parent"))?;
        let index = self.directory(parent, checkpoint)?;
        checkpoint()?;
        let mut name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Planned destination has no name"))?
            .to_os_string();
        if let Some(directory) = &self.nodes[index].directory {
            if let Some(existing) = self.known(existing_name(directory, path))? {
                name = existing;
            }
        }
        let key = self.nodes[index].rules.key(&name);
        if self.nodes[index].children.contains_key(&key) {
            return Err(collision(path));
        }
        let child = self.nodes.len();
        self.nodes.push(Node {
            directory: None,
            rules: self.nodes[index].rules,
            children: HashMap::new(),
            file: true,
        });
        self.nodes[index].children.insert(key, child);
        Ok(())
    }
}

/// With `asks`, an existing destination that cannot be opened does not end the check.
pub(in crate::systems::file_ops) fn validate<'a>(
    root: &Path,
    directories: impl Iterator<Item = &'a PathBuf>,
    files: impl Iterator<Item = &'a PathBuf>,
    asks: bool,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let mut destinations = Destinations::new(root, asks)?;
    for path in directories {
        destinations.directory(path, checkpoint)?;
    }
    for path in files {
        destinations.file(path, checkpoint)?;
    }
    checkpoint()
}

#[cfg(all(test, target_os = "windows"))]
#[path = "tests/share_roots.rs"]
mod share_root_tests;

#[cfg(all(test, unix))]
#[path = "tests/unopened_destinations.rs"]
mod unopened_tests;
