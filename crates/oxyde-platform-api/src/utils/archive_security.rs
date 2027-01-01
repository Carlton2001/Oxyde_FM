//! Archive names are untrusted data, not native filesystem paths.
use crate::platform::platform;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use oxyde_archive_protocol::utils::archive_security::unsafe_name;
pub use oxyde_archive_protocol::utils::archive_security::{
    refused_name, relative_archive_path, reserved_windows_name,
};

/// Keep all parent guards alive through parsing, including in local unit tests.
pub fn with_archive_source<T>(
    path: &Path,
    directory: Option<&str>,
    parse: impl FnOnce(File) -> Result<T, crate::models::CommandError>,
) -> Result<T, crate::models::CommandError> {
    with_archive_source_on(platform(), path, directory, parse)
}

/// Static dispatch lets a dedicated worker retain the same guards without
/// pulling unrelated native operations into its executable.
pub fn with_archive_source_on<T, P: crate::platform::Platform + ?Sized>(
    service: &P,
    path: &Path,
    directory: Option<&str>,
    parse: impl FnOnce(File) -> Result<T, crate::models::CommandError>,
) -> Result<T, crate::models::CommandError> {
    if let Some(internal) = directory {
        relative_archive_path(internal)?;
    }
    if crate::utils::archive::ArchiveFormat::from_path(path).is_none() {
        let message = if directory.is_some() {
            "Unsupported archive format"
        } else {
            "Unsupported archive search format"
        };
        return Err(crate::models::CommandError::ArchiveError(message.into()));
    }
    let parents = crate::systems::path_parents::HeldParents::new_on(service, path)?;
    let resolved = parents.resolved_path(path)?;
    parse(service.open_archive_source(&resolved, false)?)
}

/// Holds the absolute root and its ancestors against replacement on Windows.
pub struct ExtractionRoot {
    path: PathBuf,
    _ancestors: Vec<File>,
}

pub struct ExtractionDestination {
    pub path: PathBuf,
    _parents: Vec<File>,
}

impl ExtractionRoot {
    pub fn new(root: &Path) -> io::Result<Self> {
        if !root.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Extraction root must be absolute",
            ));
        }
        let mut ancestors = Vec::new();
        for ancestor in root.ancestors().collect::<Vec<_>>().into_iter().rev() {
            ancestors.push(platform().hold_archive_directory(ancestor)?);
        }
        let path = std::path::absolute(root)?;
        Ok(Self {
            path,
            _ancestors: ancestors,
        })
    }

    pub fn destination(&self, name: &str, directory: bool) -> io::Result<ExtractionDestination> {
        let relative = relative_archive_path(name)?;
        if relative.as_os_str().is_empty() && !directory {
            return Err(unsafe_name(name));
        }
        let directories = if directory {
            relative.as_path()
        } else {
            relative.parent().ok_or_else(|| unsafe_name(name))?
        };
        let mut parents = Vec::new();
        let mut current = self.path.clone();
        for component in directories.components() {
            current.push(component);
            // Native Windows lookup refuses every reparse component atomically;
            // share flags alone do not block attribute-only reparse mutation.
            parents.push(platform().ensure_archive_directory(&current)?);
        }
        Ok(ExtractionDestination {
            path: self.path.join(relative),
            _parents: parents,
        })
    }
}
