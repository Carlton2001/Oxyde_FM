//! Transfer naming is advisory; publication still uses exclusive native helpers.
use super::path_parents::HeldParents;
use crate::platform::platform;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};

pub(crate) fn same_entry(source: &Path, target: &Path) -> bool {
    // A free name is no entry: its folders need not be held to tell. A broken link
    // is an entry of its own.
    if target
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

/// Where the item `source`, to be named `name`, goes in `folder`. A phone refuses names of
/// files a computer takes.
pub(crate) fn target_in(folder: &Path, name: &OsStr, source: &Path) -> PathBuf {
    match platform().replacement_file_name(folder, name) {
        Some(replacement) if !source.is_dir() => folder.join(replacement),
        _ => folder.join(name),
    }
}

/// Longest name NTFS, ext4 and most other file systems store: 255 UTF-16 units on
/// Windows, 255 bytes elsewhere.
fn fits_name(name: &std::ffi::OsStr) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        name.encode_wide().count() <= 255
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::ffi::OsStrExt;
        name.as_bytes().len() <= 255
    }
}

/// The names a copy of an item beside it may take, in order: « name - Copy »,
/// « name - Copy (2) »…
pub(super) struct CopyNames<'a> {
    stem: &'a std::ffi::OsStr,
    extension: Option<&'a std::ffi::OsStr>,
    suffix: &'a str,
    index: usize,
}

impl<'a> CopyNames<'a> {
    pub fn new(source: &'a Path, is_directory: bool, suffix: &'a str) -> io::Result<Self> {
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
        let stem = if is_directory {
            source.file_name()
        } else {
            source.file_stem()
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing copy source name"))?;
        Ok(Self {
            stem,
            extension: (!is_directory).then(|| source.extension()).flatten(),
            suffix,
            index: 0,
        })
    }

    fn named(&self, stem: &std::ffi::OsStr) -> OsString {
        let mut name = OsString::from(stem);
        name.push(format!(" - {}", self.suffix));
        if self.index > 1 {
            name.push(format!(" ({})", self.index));
        }
        if let Some(extension) = self.extension {
            name.push(".");
            name.push(extension);
        }
        name
    }
}

impl Iterator for CopyNames<'_> {
    type Item = OsString;

    fn next(&mut self) -> Option<OsString> {
        if self.index == 10000 {
            return None;
        }
        self.index += 1;
        let mut name = self.named(self.stem);
        // A long name loses the end of its stem rather than exceed what file systems store.
        if !fits_name(&name) {
            let text = self.stem.to_string_lossy();
            let mut characters: Vec<char> = text.chars().collect();
            while !characters.is_empty() && !fits_name(&name) {
                characters.pop();
                name = self.named(std::ffi::OsStr::new(&characters.iter().collect::<String>()));
            }
        }
        Some(name)
    }
}

pub(super) fn copy_name(
    source: &Path,
    directory: &Path,
    is_directory: bool,
    suffix: &str,
    reserved: &mut HashSet<PathBuf>,
) -> io::Result<PathBuf> {
    for name in CopyNames::new(source, is_directory, suffix)? {
        let target = directory.join(name);
        if reserved.contains(&target) {
            continue;
        }
        match std::fs::symlink_metadata(&target) {
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                reserved.insert(target.clone());
                return Ok(target);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available copy name",
    ))
}

#[cfg(test)]
#[path = "transfer_naming/tests/long_names.rs"]
mod long_name_tests;

#[cfg(test)]
#[path = "transfer_naming/tests/hard_links.rs"]
mod hard_link_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_names_preserve_extensions_and_never_select_an_existing_item() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("École.txt");
        std::fs::write(&source, "original").unwrap();
        std::fs::write(root.path().join("École - Copie.txt"), "witness").unwrap();
        let mut reserved = HashSet::new();
        assert_eq!(
            copy_name(&source, root.path(), false, "Copie", &mut reserved).unwrap(),
            root.path().join("École - Copie (2).txt")
        );
        assert_eq!(
            copy_name(&source, root.path(), false, "Copie", &mut reserved).unwrap(),
            root.path().join("École - Copie (3).txt")
        );
        assert_eq!(
            copy_name(
                &root.path().join("folder.ext"),
                root.path(),
                true,
                "Copy",
                &mut reserved
            )
            .unwrap(),
            root.path().join("folder.ext - Copy")
        );
        assert_eq!(std::fs::read(source).unwrap(), b"original");
        assert_eq!(
            std::fs::read(root.path().join("École - Copie.txt")).unwrap(),
            b"witness"
        );
    }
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
