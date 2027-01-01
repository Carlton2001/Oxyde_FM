//! Transfer naming is advisory; publication still uses exclusive native helpers.
use super::copy_output::{name_length, shortened, NAME_LIMIT};
use super::path_parents::HeldParents;
use crate::platform::platform;
use crate::utils::archive::split_compound_tar_suffix;
use std::{
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};

pub(crate) fn same_entry(source: &Path, target: &Path) -> bool {
    // A free name is no entry: its folders need not be held to tell. A broken link
    // is an entry of its own.
    if crate::utils::path_security::literal(target)
        .symlink_metadata()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return false;
    }
    let compare = || -> io::Result<bool> {
        let source_parent = HeldParents::new(source)?;
        let target_parent = HeldParents::new(target)?;
        // Hard links share the file's identity under other folders: the same entry
        // also needs the same folder.
        if platform().file_identity(source_parent.directory())?
            != platform().file_identity(target_parent.directory())?
        {
            return Ok(false);
        }
        let source = platform().track_source_item(source_parent.directory(), source)?;
        let target = platform().track_source_item(target_parent.directory(), target)?;
        Ok(platform().file_identity(&source)? == platform().file_identity(&target)?)
    };
    compare().unwrap_or(false)
}

/// Where an item to be named `name` goes in `folder`. A phone and the volumes of Windows
/// refuse names Linux takes: the item gets the nearest one they accept.
pub(crate) fn target_in(folder: &Path, name: &OsStr) -> PathBuf {
    match platform().accepted_file_name(folder, name) {
        Some(replacement) => folder.join(replacement),
        None => folder.join(name),
    }
}

/// How an item whose name is taken is told from the one that has it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Apart<'a> {
    /// A copy beside its source: « name - Copy », « name - Copy (2) »…
    Copy(&'a str),
    /// An item the user keeps with the one already there: « name (2) », « name (3) »…
    Number,
}

/// The names such an item may take, in order. What tells it apart comes before the
/// extension, a whole `.tar.gz` included; a folder and a dotfile have none.
pub(super) struct FreeNames<'a> {
    stem: OsString,
    extension: OsString,
    apart: Apart<'a>,
    index: usize,
}

impl<'a> FreeNames<'a> {
    pub fn new(name: &OsStr, is_directory: bool, apart: Apart<'a>) -> io::Result<Self> {
        if let Apart::Copy(suffix) = apart {
            if suffix.is_empty()
                || suffix
                    .chars()
                    .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid copy name suffix",
                ));
            }
        }
        let (stem, extension) = match extension(name).filter(|_| !is_directory) {
            Some((stem, extension)) => {
                let mut dotted = OsString::from(".");
                dotted.push(extension);
                (stem.to_os_string(), dotted)
            }
            None => (name.to_os_string(), OsString::new()),
        };
        Ok(Self {
            stem,
            extension,
            apart,
            index: 0,
        })
    }
}

/// The name before its extension, then the extension. « 1. Introduction » has none.
fn extension(name: &OsStr) -> Option<(&OsStr, &OsStr)> {
    let compound = name.to_str().and_then(split_compound_tar_suffix);
    if let Some((stem, extension)) = compound.filter(|(stem, _)| !stem.is_empty()) {
        return Some((stem.as_ref(), extension.as_ref()));
    }
    let (name, extension) = (Path::new(name), Path::new(name).extension()?);
    let text = extension.to_string_lossy();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    Some((name.file_stem()?, extension))
}

impl Iterator for FreeNames<'_> {
    type Item = OsString;

    fn next(&mut self) -> Option<OsString> {
        if self.index == 10000 {
            return None;
        }
        self.index += 1;
        let mark = match (self.apart, self.index) {
            (Apart::Copy(suffix), 1) => format!(" - {suffix}"),
            (Apart::Copy(suffix), index) => format!(" - {suffix} ({index})"),
            (Apart::Number, index) => format!(" ({})", index + 1),
        };
        // A long name loses the end of its stem rather than exceed what file systems
        // store; an extension that long is none.
        let room = NAME_LIMIT.saturating_sub(name_length(OsStr::new(&mark)));
        let mut kept = room.saturating_sub(name_length(&self.extension));
        if kept < 8 && name_length(&self.stem) > kept {
            self.stem.push(std::mem::take(&mut self.extension));
            kept = room;
        }
        let mut name = shortened(&self.stem, kept);
        name.push(mark);
        name.push(&self.extension);
        Some(name)
    }
}

#[cfg(test)]
#[path = "transfer_naming/tests/free_names.rs"]
mod free_name_tests;

#[cfg(test)]
#[path = "transfer_naming/tests/hard_links.rs"]
mod hard_link_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_recognizes_aliases_without_conflating_equal_contents() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("file.txt");
        std::fs::write(&source, "same").unwrap();
        let other = root.path().join("other.txt");
        std::fs::write(&other, "same").unwrap();
        assert!(same_entry(&source, &root.path().join("./file.txt")));
        assert!(!same_entry(&source, &other));
    }
}
