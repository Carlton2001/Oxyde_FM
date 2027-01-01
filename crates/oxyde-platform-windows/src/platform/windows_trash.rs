use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

pub(super) mod listing;
pub(super) mod purge;

/// The `$I…` record beside the `$R…` content `id` names.
pub(super) fn record_of(id: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    const DOLLAR: u16 = b'$' as u16;
    const KIND: [u16; 2] = [b'R' as u16, b'r' as u16];
    // The extension of the item may not be valid UTF-16.
    let mut name: Vec<u16> = id.file_name()?.encode_wide().collect();
    match name.as_mut_slice() {
        [DOLLAR, kind, _, ..] if KIND.contains(kind) => *kind = u16::from(b'I'),
        _ => return None,
    }
    Some(id.with_file_name(OsString::from_wide(&name)))
}

/// The Shell may expose an opaque `$R…` name. Its `$I…` sidecar records
/// the original path, including extensions hidden by the Shell.
pub(super) fn original_path(id: &Path) -> Option<PathBuf> {
    let metadata = record_of(id)?;
    let mut file = super::platform()
        .open_archive_source(&metadata, false)
        .ok()?;
    parse_original_path(&metadata_bytes(&mut file).ok()?)
}

/// Whether `path` names an item of the bin `user` has on a local drive. There, an item is its
/// content and its record, so that the Shell need not list the whole bin to know it.
fn in_bin_of(user: &str, path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let drive = matches!(
        parts.next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    let names = |part: Option<Component>, name: &str| {
        part.is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(name))
    };
    drive
        && parts.next() == Some(Component::RootDir)
        && names(parts.next(), "$Recycle.Bin")
        && names(parts.next(), user)
        && parts.count() == 1
        && !super::hardware::is_network_path(path)
}

/// An item whose content and record are both there.
fn is_whole(path: &Path) -> bool {
    let there = |path: &Path| path.symlink_metadata().is_ok();
    there(path) && record_of(path).is_some_and(|record| there(&record))
}

pub(super) fn transfer_entries(
    paths: &[PathBuf],
) -> Result<Vec<super::TrashTransferEntry>, String> {
    // Most transfers never touch the Recycle Bin: avoid a Shell enumeration.
    let candidates: Vec<_> = paths
        .iter()
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("$r")
            }) && path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("$Recycle.bin"))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let normalize = |path: &Path| {
        path.to_string_lossy()
            .replace('/', "\\")
            .trim_start_matches("\\\\?\\")
            .to_lowercase()
    };
    let user = super::windows_user_token::current_user_sid();
    let own = |path: &&PathBuf| user.as_ref().is_some_and(|user| in_bin_of(user, path));
    let listed: Option<std::collections::HashSet<String>> = if candidates.iter().all(own) {
        None
    } else {
        let items = list_items()?;
        let ids = items.iter().map(|item| normalize(Path::new(&item.id)));
        Some(ids.collect())
    };
    candidates
        .into_iter()
        .map(|path| {
            let available = match &listed {
                Some(listed) => listed.contains(&normalize(path)),
                None => is_whole(path),
            };
            if !available {
                return Err(format!(
                    "Trash entry is no longer available: {}",
                    path.display()
                ));
            }
            let metadata_path = record_of(path).ok_or("Invalid trash filename")?;
            let mut metadata_file = super::platform()
                .open_archive_source(&metadata_path, false)
                .map_err(|error| error.to_string())?;
            let bytes = metadata_bytes(&mut metadata_file).map_err(|error| error.to_string())?;
            let original_path = parse_original_path(&bytes)
                .ok_or_else(|| format!("Cannot read original trash name: {}", path.display()))?;
            let metadata_identity =
                crate::models::transaction::HistoryFileIdentity::from_file(&metadata_file)
                    .map_err(|error| error.to_string())?;
            let metadata_hash = blake3::hash(&bytes).to_hex().to_string();
            Ok(super::TrashTransferEntry {
                path: path.clone(),
                original_path,
                metadata_path,
                metadata_identity,
                metadata_hash,
            })
        })
        .collect()
}

pub(super) fn detach_metadata(
    entry: &super::TrashTransferEntry,
) -> Result<Option<super::DetachedTrashMetadata>, String> {
    detach_metadata_checked(entry).map_err(|error| error.to_string())
}

fn detach_metadata_checked(
    entry: &super::TrashTransferEntry,
) -> std::io::Result<Option<super::DetachedTrashMetadata>> {
    if entry.path.try_exists()? {
        return Ok(None);
    }
    let parents = crate::systems::path_parents::HeldParents::new(&entry.metadata_path)?;
    let source = parents.resolved_path(&entry.metadata_path)?;
    // This handle denies both writers and replacement until validation and rename
    // finish. No hard-link-by-name or subsequent unlink can adopt another object.
    let mut file = super::platform().open_copied_file(parents.directory(), &source)?;
    if !entry.metadata_identity.matches(&file)? {
        return Err(std::io::Error::other(
            "Trash metadata was replaced; preserved",
        ));
    }
    let bytes = metadata_bytes(&mut file)?;
    if parse_original_path(&bytes).as_ref() != Some(&entry.original_path)
        || blake3::hash(&bytes).to_hex().as_str() != entry.metadata_hash
    {
        return Err(std::io::Error::other(format!(
            "Trash metadata changed during transfer: {}",
            entry.path.display()
        )));
    }
    // Capture before mutation: a sidecar without a usable proof stays restorable.
    let identity = crate::models::transaction::HistoryMoveIdentity::from_file(&file)?;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let backup = entry
        .metadata_path
        .with_file_name(format!(".oxyde-trash-{}.tmp", uuid::Uuid::new_v4()));
    super::platform().rename_operation_file(
        &file,
        &source,
        parents.directory(),
        &parents.resolved_path(&backup)?,
        false,
    )?;
    // The backup already exists and must remain recoverable if cosmetic hiding
    // fails. Update the retained object, never a substituted path.
    if let Err(error) = hide_metadata(&file) {
        log::warn!(
            "Detached trash metadata remains recoverable at {}: {error}",
            backup.display()
        );
    }
    Ok(Some(super::DetachedTrashMetadata {
        source: entry.metadata_path.clone(),
        backup,
        identity,
        hash,
    }))
}

// Covers the maximal Windows UTF-16 path plus the metadata header, without
// trusting a malformed length or allocating an unbounded sidecar.
const MAX_METADATA_BYTES: u64 = 128 * 1024;
pub(super) fn metadata_bytes(file: &mut std::fs::File) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    if file.metadata()?.len() > MAX_METADATA_BYTES {
        return Err(std::io::Error::other("Trash metadata is too large"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_METADATA_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_METADATA_BYTES {
        return Err(std::io::Error::other("Trash metadata is too large"));
    }
    Ok(bytes)
}

fn hide_metadata(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FileBasicInfo, SetFileInformationByHandle, FILE_BASIC_INFO},
    };
    let attributes = file.metadata()?.file_attributes();
    let info = FILE_BASIC_INFO {
        FileAttributes: (attributes & !0x80) | 2,
        ..Default::default()
    };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&info as *const FILE_BASIC_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
        .map_err(|error| std::io::Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32))
    }
}

pub(super) fn parse_original_path(bytes: &[u8]) -> Option<PathBuf> {
    let version = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    let path_bytes = match version {
        // v1: a fixed MAX_PATH buffer immediately after the 24-byte header.
        1 => bytes.get(24..544)?,
        // v2: a UTF-16 code-unit count precedes the variable-length buffer.
        2 => {
            let count = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?) as usize;
            bytes.get(28..28usize.checked_add(count.checked_mul(2)?)?)?
        }
        _ => return None,
    };
    // Both formats include a NUL terminator; it must not become part of a
    // Rust filename or cause the shortcut extension correction to append twice.
    let wide: Vec<u16> = path_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    let path = PathBuf::from(OsString::from_wide(&wide));
    path.is_absolute().then_some(path)
}

/// The trash crate leaves COM initialized as a single-threaded apartment on
/// the calling thread for good, so the call runs on a thread of its own that
/// ends right after, instead of on a pool thread other work reuses.
pub(super) fn list_items() -> Result<Vec<trash::TrashItem>, String> {
    std::thread::Builder::new()
        .name("oxyde-trash-list".into())
        .spawn(|| match trash::os_limited::list() {
            // The crate refuses them all for one name that is not valid Unicode.
            Err(trash::Error::ConvertOsString { .. }) => items_by_record(),
            listed => listed.map_err(|error| error.to_string()),
        })
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "Recycle Bin listing panicked".to_string())?
}

/// Their names come from their records, which `list_items` does not read.
fn items_by_record() -> Result<Vec<trash::TrashItem>, String> {
    let entries = listing::list()?.into_iter();
    let item = |entry: crate::models::TrashEntry| {
        let original = original_path(Path::new(&entry.path))?;
        Some(trash::TrashItem {
            id: entry.path.into(),
            name: original.file_name()?.to_os_string(),
            original_parent: original.parent()?.to_path_buf(),
            time_deleted: i64::try_from(entry.deleted_time / 1000).ok()?,
        })
    };
    Ok(entries.filter_map(item).collect())
}

#[cfg(test)]
#[path = "windows_trash/tests/fixture.rs"]
mod fixture;
#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;

    #[test]
    fn only_items_of_the_users_own_bin_are_known_without_listing_it() {
        let user = "S-1-5-21-1-2-3-1001";
        let own = |path: &str| in_bin_of(user, Path::new(path));
        assert!(own(r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1001\$RABC.txt"));
        assert!(own(r"\\?\c:\$RECYCLE.BIN\s-1-5-21-1-2-3-1001\$RABC"));
        for other in [
            r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1002\$RABC.txt",
            r"C:\Old disk\$Recycle.Bin\S-1-5-21-1-2-3-1001\$RABC.txt",
            r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1001\$RABC\$Rinside.txt",
            r"C:$Recycle.Bin\S-1-5-21-1-2-3-1001\$RABC.txt",
            r"\\server\share\$Recycle.Bin\S-1-5-21-1-2-3-1001\$RABC.txt",
        ] {
            assert!(!own(other), "{other}");
        }
    }

    #[test]
    fn an_item_is_available_only_with_both_its_content_and_its_record() {
        let root = tempfile::tempdir().unwrap();
        let (content, record) = (root.path().join("$Ra.txt"), root.path().join("$Ia.txt"));
        std::fs::write(&record, b"record").unwrap();
        assert!(!is_whole(&content));
        std::fs::write(&content, b"content").unwrap();
        assert!(is_whole(&content));
        std::fs::remove_file(&record).unwrap();
        assert!(!is_whole(&content));
    }

    #[test]
    fn metadata_detach_preserves_same_content_replacements_and_in_place_edits_since_selection() {
        for replacement in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("$Rfixture.txt");
            let sidecar = root.path().join("$Ifixture.txt");
            let saved = root.path().join("saved-metadata");
            let original = root.path().join("selected.txt");
            let bytes = metadata(2, &original.to_string_lossy());
            std::fs::write(&sidecar, &bytes).unwrap();
            let entry = selected_metadata(path, &sidecar, original.clone());
            let expected = if replacement {
                std::fs::rename(&sidecar, &saved).unwrap();
                bytes.clone()
            } else {
                let mut changed = bytes.clone();
                changed[8] = 42; // Alter size metadata, retain the exact original path.
                changed
            };
            std::fs::write(&sidecar, &expected).unwrap();
            assert!(detach_metadata(&entry).is_err());
            assert_eq!(std::fs::read(&sidecar).unwrap(), expected);
            if replacement {
                assert_eq!(std::fs::read(&saved).unwrap(), bytes);
                std::fs::remove_file(&sidecar).unwrap();
                std::fs::rename(&saved, &sidecar).unwrap();
            } else {
                std::fs::write(&sidecar, &bytes).unwrap();
            }
            let detached = detach_metadata(&entry).unwrap().unwrap();
            assert_eq!(std::fs::read(&detached.backup).unwrap(), bytes);
        }
    }

    #[test]
    fn metadata_detach_refuses_changed_or_oversized_source_before_any_effect() {
        for oversized in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("$Rfixture.txt");
            let sidecar = root.path().join("$Ifixture.txt");
            let original = root.path().join("expected.txt");
            let bytes = if oversized {
                vec![0; 128 * 1024 + 1]
            } else {
                metadata(2, &root.path().join("independent.txt").to_string_lossy())
            };
            std::fs::write(&sidecar, &bytes).unwrap();
            let entry = selected_metadata(path, &sidecar, original);
            assert!(detach_metadata(&entry).is_err());
            assert_eq!(std::fs::read(&sidecar).unwrap(), bytes);
            assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn metadata_detach_preserves_a_payload_that_has_not_been_removed() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("$Rfixture.txt");
        let sidecar = root.path().join("$Ifixture.txt");
        std::fs::write(&path, b"remaining payload").unwrap();
        std::fs::write(&sidecar, b"remaining metadata").unwrap();
        let entry = selected_metadata(path.clone(), &sidecar, root.path().join("original.txt"));
        assert!(detach_metadata(&entry).unwrap().is_none());
        assert_eq!(std::fs::read(path).unwrap(), b"remaining payload");
        assert_eq!(std::fs::read(sidecar).unwrap(), b"remaining metadata");
    }

    #[test]
    fn original_names_exclude_terminator_and_padding_in_both_formats() {
        for version in [1, 2] {
            for path in [
                r"C:\Documents\Dossier école",
                r"C:\Documents\Rapport école 🦀.txt",
                r"C:\Documents\Raccourci école.lnk",
                r"\\serveur\partage\Lien école.url",
            ] {
                assert_eq!(
                    parse_original_path(&metadata(version, path)),
                    Some(path.into())
                );
            }
        }
    }

    #[test]
    fn truncated_or_unknown_metadata_has_no_original_path() {
        for version in [1, 2] {
            let bytes = metadata(version, r"C:\Documents\Rapport.txt");
            for end in 0..bytes.len() {
                assert_eq!(parse_original_path(&bytes[..end]), None);
            }
        }
        assert_eq!(
            parse_original_path(&metadata(3, r"C:\Documents\Rapport.txt")),
            None
        );
        let mut bytes = metadata(2, r"C:\Documents\Rapport.txt");
        bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse_original_path(&bytes), None);
    }

    #[test]
    fn empty_or_relative_original_paths_are_rejected() {
        for version in [1, 2] {
            for path in ["", "Rapport.txt", r"C:Rapport.txt"] {
                assert_eq!(parse_original_path(&metadata(version, path)), None);
            }
        }
    }
}
