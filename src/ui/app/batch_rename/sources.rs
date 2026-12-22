//! What joins the list: the entries given, or the contents of folders. Runs off the UI
//! thread; entries that cannot be read are reported, never dropped silently.
use oxyde_core::utils::compare_natural;
use oxyde_fs::commands::batch_rename::Progress;
use oxyde_platform_api::utils::visibility::ShownEntries;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Depth {
    /// The entries themselves: a folder is renamed, not opened.
    Itself,
    /// The files directly in the folders.
    Files,
    /// The folders, with all they contain.
    Everything,
    /// All the folders contain, without the folders, which are in the list.
    Content,
}

#[derive(Debug, Default)]
pub(super) struct Found {
    pub paths: Vec<PathBuf>,
    /// Entries already in the list.
    pub known: usize,
    /// Entries of the folders walked that the panel hides, as it shows hidden files or not.
    pub hidden: usize,
    pub refused: Vec<(PathBuf, String)>,
}

/// `None` when stopped. `shown` is whether the panel shows hidden and system entries: a
/// folder walked gives what the panel would, the entries given joining in any case.
pub(super) fn find(
    given: Vec<PathBuf>,
    depth: Depth,
    listed: &[PathBuf],
    shown: (bool, bool),
    progress: &Progress,
) -> Option<Found> {
    let mut search = Search {
        seen: listed.iter().cloned().collect(),
        walked: HashSet::new(),
        found: Found::default(),
        shown,
        progress,
    };
    for path in given {
        match depth {
            Depth::Itself => search.add(path, None),
            Depth::Files => search.folder(&path, false, None),
            Depth::Everything | Depth::Content => {
                let directory = search.directory(&path);
                if depth == Depth::Everything {
                    search.add(path.clone(), None);
                }
                if directory {
                    search.folder(&path, true, volume(&path));
                }
            }
        }
        if progress.cancelled() {
            return None;
        }
    }
    Some(search.found)
}

struct Search<'a> {
    seen: HashSet<PathBuf>,
    /// Folders walked whole: one given with a folder holding it is read once.
    walked: HashSet<PathBuf>,
    found: Found,
    shown: (bool, bool),
    progress: &'a Progress,
}

impl Search<'_> {
    /// `refusal` is the reason the entry's kind could not be read.
    fn add(&mut self, path: PathBuf, refusal: Option<io::Error>) {
        // A volume has no name to change here.
        let refusal = match refusal {
            None if path.file_name().is_none() => Some(io::ErrorKind::InvalidInput.into()),
            None => std::fs::symlink_metadata(&path).err(),
            refusal => refusal,
        };
        if let Some(error) = refusal {
            self.found.refused.push((path, error.to_string()));
        } else if self.seen.insert(path.clone()) {
            self.found.paths.push(path);
        } else {
            self.found.known += 1;
        }
    }

    /// A link to a folder is an entry like another.
    fn directory(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
    }

    /// The entries of `folder`: its files, then each of its folders and what it holds.
    /// Links are not followed, nor another volume mounted there.
    fn folder(&mut self, folder: &Path, inside: bool, device: Option<u64>) {
        if self.progress.cancelled() || (inside && !self.walked.insert(folder.to_path_buf())) {
            return;
        }
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                let refused = (folder.to_path_buf(), error.to_string());
                return self.found.refused.push(refused);
            }
        };
        let mut files = Vec::new();
        let mut folders = Vec::new();
        // A hidden folder is not entered: what it holds is hidden too.
        let shown = ShownEntries::load(folder, self.shown.0, self.shown.1);
        for entry in entries {
            let kind = entry.and_then(|entry| Ok((entry.path(), entry.metadata()?)));
            match kind {
                Ok((path, metadata)) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if !shown.shows(&metadata, &name) {
                        self.found.hidden += 1;
                    } else if metadata.is_dir() {
                        folders.push(path);
                    } else {
                        files.push(path);
                    }
                }
                Err(error) => {
                    let refused = (folder.to_path_buf(), error.to_string());
                    self.found.refused.push(refused);
                }
            }
        }
        let name = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        for list in [&mut files, &mut folders] {
            list.sort_by(|a, b| compare_natural(&name(a), &name(b)));
        }
        for path in files {
            self.add(path, None);
        }
        if inside {
            for path in folders {
                self.add(path.clone(), None);
                if device == volume(&path) {
                    self.folder(&path, true, device);
                }
            }
        }
    }
}

/// The volume holding a folder. Windows mounts volumes in folders through links, which
/// are not followed.
fn volume(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(std::fs::symlink_metadata(path).ok()?.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

#[cfg(test)]
#[path = "tests/sources.rs"]
mod tests;
