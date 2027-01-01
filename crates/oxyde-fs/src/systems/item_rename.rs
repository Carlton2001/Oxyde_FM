//! Non-replacing rename shared by direct actions and history.
use super::path_parents::HeldParents;
use crate::platform::platform;
use std::{io, path::Path};

#[cfg(test)]
pub(crate) fn rename(source: &Path, destination: &Path) -> io::Result<()> {
    rename_with_checkpoint(source, destination, &mut || Ok(()))
}

#[cfg(test)]
pub(crate) fn rename_with_checkpoint(
    source: &Path,
    destination: &Path,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<()> {
    rename_captured_with_checkpoint(source, destination, None, checkpoint).map(|_| ())
}

/// Capture from the very handle used for renaming, never by reopening its name.
pub fn rename_captured_with_checkpoint(
    source: &Path,
    destination: &Path,
    expected: Option<crate::models::transaction::HistoryFileIdentity>,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<Option<crate::models::transaction::HistoryFileIdentity>> {
    if source == destination {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid rename destination",
        ));
    }
    // The history gives back a name the device once took.
    if let (None, Some(folder), Some(name)) =
        (expected, destination.parent(), destination.file_name())
    {
        if platform().replacement_file_name(folder, name).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The device refuses this name",
            ));
        }
    }
    let parents = HeldParents::new(source)?;
    // Direct UI renames stay in one directory. Existing history entries may
    // refer to distinct parents; retain both without weakening exclusive publication.
    let separate_destination = if source.parent() != destination.parent() {
        Some(HeldParents::new(destination)?)
    } else {
        None
    };
    let destination_parents = separate_destination.as_ref().unwrap_or(&parents);
    rename_held_with_checkpoint(
        (source, &parents),
        (destination, destination_parents),
        expected,
        checkpoint,
    )
}

/// As `rename_captured_with_checkpoint`, below folders already held, which the caller may keep
/// from one item to the next.
pub(crate) fn rename_held_with_checkpoint(
    (source, parents): (&Path, &HeldParents),
    (destination, destination_parents): (&Path, &HeldParents),
    expected: Option<crate::models::transaction::HistoryFileIdentity>,
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<Option<crate::models::transaction::HistoryFileIdentity>> {
    let source = parents.resolved_path(source)?;
    let destination = destination_parents.resolved_path(destination)?;
    let file = platform().open_rename_item(parents.directory(), &source)?;
    if let Some(expected) = expected {
        if !expected.matches(&file)? {
            return Err(history_failure(&source, true));
        }
    }
    let case_only =
        match platform().track_source_item(destination_parents.directory(), &destination) {
            Ok(target)
                if !same_case_only_entry(
                    &file,
                    &target,
                    parents,
                    destination_parents,
                    &source,
                    &destination,
                )? =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Rename target already exists",
                ));
            }
            Ok(_) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
    checkpoint()?;
    for parent in [parents.directory(), destination_parents.directory()] {
        let metadata = parent.metadata()?;
        if !metadata.is_dir() || platform().file_attributes(&metadata, "").2 {
            return Err(io::Error::other(
                "Rename parent changed during the operation",
            ));
        }
    }
    platform()
        .rename_operation_item(
            &file,
            &source,
            parents.directory(),
            destination_parents.directory(),
            &destination,
        )
        .map_err(|error| {
            // Linux sees both spellings as the same name there and changes nothing.
            if case_only && error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    crate::models::error::CaseOnlyRenameIgnored,
                )
            } else if error.kind() == io::ErrorKind::AlreadyExists {
                // Keep the existing translated conflict message independent of OS locale.
                io::Error::new(io::ErrorKind::AlreadyExists, "Rename target already exists")
            } else {
                error
            }
        })?;
    // The rename is already complete: failed capture disables history without
    // turning a successful operation into a misleading, unjournaled failure.
    let file = platform()
        .reopened_item(destination_parents.directory(), &destination)
        .unwrap_or(file);
    Ok(
        crate::models::transaction::HistoryFileIdentity::from_file(&file)
            .map_err(|error| {
                log::warn!(
                    "Rename identity unavailable for {}: {error}",
                    destination.display()
                )
            })
            .ok(),
    )
}

/// Identity alone is insufficient: two hard links are independent directory
/// entries. Only a name-equivalent spelling in the same bound parent qualifies.
pub(crate) fn same_case_only_entry(
    source_file: &std::fs::File,
    target_file: &std::fs::File,
    source_parent: &HeldParents,
    target_parent: &HeldParents,
    source: &Path,
    destination: &Path,
) -> io::Result<bool> {
    let (Some(source_name), Some(target_name)) = (source.file_name(), destination.file_name())
    else {
        return Ok(false);
    };
    if source_name == target_name {
        return Ok(false);
    }
    let rules = platform().file_name_rules(target_parent.directory())?;
    if rules.key(source_name) != rules.key(target_name) {
        return Ok(false);
    }
    Ok(platform().file_identity(source_parent.directory())?
        == platform().file_identity(target_parent.directory())?
        && platform().file_identity(source_file)? == platform().file_identity(target_file)?)
}

/// Whether `source` and `destination`, in one folder, are two spellings of one entry.
pub fn changes_only_case(source: &Path, destination: &Path) -> io::Result<bool> {
    let parents = HeldParents::new(source)?;
    let source = parents.resolved_path(source)?;
    let destination = parents.resolved_path(destination)?;
    let [file, target] =
        [&source, &destination].map(|path| platform().track_source_item(parents.directory(), path));
    same_case_only_entry(&file?, &target?, &parents, &parents, &source, &destination)
}

fn history_failure(path: &Path, changed: bool) -> io::Error {
    io::Error::other(crate::models::error::HistoryRenameFailure {
        issue: if changed {
            crate::models::error::HistoryIdentityIssue::Changed
        } else {
            crate::models::error::HistoryIdentityIssue::Unverified
        },
        path: path.to_string_lossy().into_owned(),
    })
}

pub(crate) fn rename_from_history(
    source: &Path,
    destination: &Path,
    expected: Option<crate::models::transaction::HistoryFileIdentity>,
) -> io::Result<Option<crate::models::transaction::HistoryFileIdentity>> {
    let expected = expected.ok_or_else(|| history_failure(source, false))?;
    rename_captured_with_checkpoint(source, destination, Some(expected), &mut || Ok(()))
}

#[cfg(all(test, target_os = "windows"))]
#[path = "item_rename/tests/case_only.rs"]
mod case_only_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "item_rename/tests/linux_case.rs"]
mod linux_case_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(path: &Path) -> crate::platform::FileIdentity {
        let parents = HeldParents::new(path).unwrap();
        let file = platform()
            .open_rename_item(parents.directory(), &parents.resolved_path(path).unwrap())
            .unwrap();
        platform().file_identity(&file).unwrap()
    }

    #[test]
    fn captured_rename_proof_follows_files_and_directories_without_retaining_handles() {
        for directory in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("source");
            let renamed = root.path().join("renamed");
            let displaced = root.path().join("displaced");
            if directory {
                std::fs::create_dir(&source).unwrap();
            } else {
                std::fs::write(&source, b"selected file").unwrap();
            }
            let proof = rename_captured_with_checkpoint(&source, &renamed, None, &mut || Ok(()))
                .unwrap()
                .unwrap();
            // A durable proof must not hold a handle that prevents independent rename.
            std::fs::rename(&renamed, &displaced).unwrap();
            if directory {
                std::fs::create_dir(&renamed).unwrap();
            } else {
                std::fs::write(&renamed, b"selected file").unwrap();
            }
            let error = rename_from_history(&renamed, &source, Some(proof)).unwrap_err();
            assert!(matches!(crate::models::CommandError::from(error),
                crate::models::CommandError::HistoryRename(failure)
                if failure.issue == crate::models::error::HistoryIdentityIssue::Changed));
            assert!(renamed.exists());
            assert!(displaced.exists());
            assert!(!source.exists());
            if directory {
                std::fs::remove_dir(&renamed).unwrap();
            } else {
                std::fs::remove_file(&renamed).unwrap();
            }
            std::fs::rename(&displaced, &renamed).unwrap();
            for _ in 0..2 {
                rename_from_history(&renamed, &source, Some(proof)).unwrap();
                rename_from_history(&source, &renamed, Some(proof)).unwrap();
            }
        }
    }

    #[test]
    fn rename_history_without_proof_preserves_existing_source() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.txt");
        let destination = root.path().join("renamed.txt");
        std::fs::write(&source, b"selected file").unwrap();
        let error = rename_from_history(&source, &destination, None).unwrap_err();
        assert!(matches!(crate::models::CommandError::from(error),
            crate::models::CommandError::HistoryRename(failure)
            if failure.issue == crate::models::error::HistoryIdentityIssue::Unverified));
        assert_eq!(std::fs::read(&source).unwrap(), b"selected file");
        assert!(!destination.exists());
    }

    #[test]
    fn late_rename_destination_preserves_both_files() {
        for separate_parent in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let source = temp.path().join("source.txt");
            let target_parent = if separate_parent {
                let parent = temp.path().join("another-directory");
                std::fs::create_dir(&parent).unwrap();
                parent
            } else {
                temp.path().to_path_buf()
            };
            let destination = target_parent.join("target.txt");
            std::fs::write(&source, b"selected source").unwrap();
            let result = rename_with_checkpoint(&source, &destination, &mut || {
                std::fs::write(&destination, b"late independent file")
            });
            let error = result.expect_err("late rename destination was overwritten");
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(error.to_string(), "Rename target already exists");
            assert_eq!(std::fs::read(&source).unwrap(), b"selected source");
            assert_eq!(
                std::fs::read(&destination).unwrap(),
                b"late independent file"
            );
        }
    }

    #[test]
    fn rename_preserves_nonempty_directories_and_rejects_late_directory_targets() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("renamed");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("child.txt"), b"selected child").unwrap();
        let selected_identity = identity(&source);
        let error = rename_with_checkpoint(&source, &destination, &mut || {
            std::fs::create_dir(&destination)?;
            std::fs::write(destination.join("witness.txt"), b"independent child")
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(source.join("child.txt")).unwrap(),
            b"selected child"
        );
        assert_eq!(
            std::fs::read(destination.join("witness.txt")).unwrap(),
            b"independent child"
        );
        let destination = temp.path().join("available");
        rename(&source, &destination).unwrap();
        assert!(!source.exists());
        assert_eq!(
            std::fs::read(destination.join("child.txt")).unwrap(),
            b"selected child"
        );
        assert_eq!(identity(&destination), selected_identity);
    }

    #[test]
    fn cancelled_rename_leaves_source_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.txt");
        let destination = temp.path().join("target.txt");
        std::fs::write(&source, b"selected source").unwrap();
        let error = rename_with_checkpoint(&source, &destination, &mut || {
            Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(std::fs::read(source).unwrap(), b"selected source");
        assert!(!destination.exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn rename_source_cannot_be_substituted_after_it_is_opened() {
        let temp = tempfile::tempdir().unwrap();
        for directory in [false, true] {
            let source = temp.path().join(if directory { "folder" } else { "file" });
            let destination = source.with_extension("renamed");
            let displaced = source.with_extension("displaced");
            if directory {
                std::fs::create_dir(&source).unwrap();
                std::fs::write(source.join("child"), b"selected").unwrap();
            } else {
                std::fs::write(&source, b"selected").unwrap();
            }
            let selected_identity = identity(&source);
            rename_with_checkpoint(&source, &destination, &mut || {
                assert!(std::fs::rename(&source, &displaced).is_err());
                Ok(())
            })
            .unwrap();
            assert!(!source.exists());
            assert!(!displaced.exists());
            assert_eq!(identity(&destination), selected_identity);
            assert_eq!(
                std::fs::read(if directory {
                    destination.join("child")
                } else {
                    destination
                })
                .unwrap(),
                b"selected"
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn rename_stays_in_the_bound_parent_when_a_junction_is_retargeted() {
        use crate::platform::windows_reparse_tests::{junction, Retarget};
        let temp = tempfile::tempdir().unwrap();
        let selected = temp.path().join("selected");
        let outside = temp.path().join("outside");
        std::fs::create_dir(&selected).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(selected.join("old"), b"selected").unwrap();
        std::fs::write(outside.join("old"), b"outside source").unwrap();
        std::fs::write(outside.join("new"), b"outside destination").unwrap();
        let link = temp.path().join("link");
        let template = temp.path().join("template");
        junction(&link, &selected);
        junction(&template, &outside);
        let retarget = Retarget::new(&link, &template);
        rename_with_checkpoint(&link.join("old"), &link.join("new"), &mut || {
            retarget.apply();
            Ok(())
        })
        .unwrap();
        assert!(!selected.join("old").exists());
        assert_eq!(std::fs::read(selected.join("new")).unwrap(), b"selected");
        assert_eq!(
            std::fs::read(outside.join("old")).unwrap(),
            b"outside source"
        );
        assert_eq!(
            std::fs::read(outside.join("new")).unwrap(),
            b"outside destination"
        );
        drop(retarget);
        std::fs::remove_dir(link).unwrap();
        std::fs::remove_dir(template).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn rename_changes_a_junction_entry_without_touching_its_target() {
        use crate::platform::windows_reparse_tests::junction;
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("witness"), b"untouched").unwrap();
        let source = temp.path().join("link");
        let destination = temp.path().join("renamed-link");
        junction(&source, &outside);
        rename(&source, &destination).unwrap();
        assert!(!source.exists());
        assert!(
            platform()
                .file_attributes(&std::fs::symlink_metadata(&destination).unwrap(), "")
                .2
        );
        assert_eq!(
            std::fs::read(destination.join("witness")).unwrap(),
            b"untouched"
        );
        assert_eq!(
            std::fs::read(outside.join("witness")).unwrap(),
            b"untouched"
        );
        std::fs::remove_dir(destination).unwrap();
    }
}
