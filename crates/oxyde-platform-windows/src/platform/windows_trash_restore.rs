//! Restore the selected payload itself; never overwrite or retry a guessed name.
use super::{Administrator, AdministratorError, FileIdentity, ProtectedChange};
use crate::{
    models::error::{TrashRestoreFailure, TrashRestoreIssue},
    systems::path_parents::{HeldParents, SharedParents},
};
use std::{
    collections::HashMap,
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
fn failure(issue: TrashRestoreIssue, path: &Path, detail: impl ToString) -> io::Error {
    log::warn!(target: "oxyde::trash_restore", "stage=native_validation_or_move issue={issue:?} path={path:?} error={}", detail.to_string());
    io::Error::other(TrashRestoreFailure {
        issue,
        path: path.to_string_lossy().into_owned(),
        detail: detail.to_string(),
    })
}
fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches("\\\\?\\")
        .to_lowercase()
}
/// The guards kept from one item to the next: those of the bin, and of the original folder.
#[derive(Default)]
struct Folders {
    bin: SharedParents,
    original: SharedParents,
}
struct Selection {
    payload: File,
    metadata: File,
    source: PathBuf,
    metadata_path: PathBuf,
    original: PathBuf,
    destination: Arc<HeldParents>,
    _source_parents: Arc<HeldParents>,
}
/// An antivirus scanner may hold what was just recycled for a moment.
fn opened_after_scan(open: impl Fn() -> io::Result<File>) -> io::Result<File> {
    const SHARING_VIOLATION: i32 = 32;
    const LONGEST: Duration = Duration::from_secs(1);
    let begun = Instant::now();
    loop {
        match open() {
            Err(error)
                if error.raw_os_error() == Some(SHARING_VIOLATION) && begun.elapsed() < LONGEST =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

impl Selection {
    fn new(item: &trash::TrashItem) -> io::Result<Self> {
        Self::new_in(item, &mut Folders::default())
    }
    fn new_in(item: &trash::TrashItem, folders: &mut Folders) -> io::Result<Self> {
        use TrashRestoreIssue::{Changed, Unavailable};
        let source = PathBuf::from(&item.id);
        let original = item.original_path();
        let leaf = source
            .file_name()
            .ok_or_else(|| failure(Unavailable, &source, "Missing payload name"))?
            .to_string_lossy();
        if !leaf
            .get(..2)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("$R"))
            || leaf.len() <= 2
            || !original.is_absolute()
            || !source.is_absolute()
            || !source
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("$Recycle.Bin"))
        {
            return Err(failure(Unavailable, &source, "Invalid trash selection"));
        }
        let parents = folders.bin.of(&source).cloned().map_err(|error| {
            failure(
                Unavailable,
                &source,
                format!("stage=hold_source_parents: {error:?}"),
            )
        })?;
        let metadata_path = source.with_file_name(format!("$I{}", &leaf[2..]));
        let resolved = parents.resolved_path(&metadata_path)?;
        let open = || super::platform().open_copied_file(parents.directory(), &resolved);
        let mut metadata = opened_after_scan(open).map_err(|error| {
            failure(
                Unavailable,
                &metadata_path,
                format!("stage=open_metadata: {error:?}"),
            )
        })?;
        let bytes = super::windows_trash::metadata_bytes(&mut metadata).map_err(|error| {
            failure(
                Unavailable,
                &metadata_path,
                format!("stage=read_metadata: {error:?}"),
            )
        })?;
        let mut captured_original = super::windows_trash::parse_original_path(&bytes)
            .ok_or_else(|| failure(Unavailable, &metadata_path, "Invalid original path"))?;
        // Preserve the existing shortcut correction, before any native move.
        if let Some(extension) = source.extension().filter(|extension| {
            ["lnk", "url"]
                .iter()
                .any(|value| extension.to_string_lossy().eq_ignore_ascii_case(value))
        }) {
            if !captured_original.extension().is_some_and(|current| {
                current
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&extension.to_string_lossy())
            }) {
                let mut name = captured_original
                    .file_name()
                    .ok_or_else(|| failure(Unavailable, &metadata_path, "Missing original name"))?
                    .to_os_string();
                name.push(".");
                name.push(extension);
                captured_original.set_file_name(name);
            }
        }
        if normalized(&captured_original) != normalized(&original) {
            return Err(failure(
                Changed,
                &source,
                "Original trash path changed since selection",
            ));
        }
        let resolved = parents.resolved_path(&source)?;
        let open = || super::platform().open_rename_item(parents.directory(), &resolved);
        let payload = opened_after_scan(open).map_err(|error| {
            failure(
                Unavailable,
                &source,
                format!("stage=open_payload: {error:?}"),
            )
        })?;
        let destination = folders.original.of(&original).cloned().map_err(|error| {
            failure(
                Unavailable,
                &original,
                format!("stage=hold_destination_parents: {error:?}"),
            )
        })?;
        Ok(Self {
            payload,
            metadata,
            source: parents.resolved_path(&source)?,
            metadata_path: parents.resolved_path(&metadata_path)?,
            original,
            destination,
            _source_parents: parents,
        })
    }
    /// Whether it has the rights of its folder again.
    fn restore(self, checkpoint: &mut dyn FnMut() -> io::Result<()>) -> io::Result<bool> {
        checkpoint()?;
        self.destination
            .rename(&self.payload, &self.source, &self.original, false)
            .map_err(|error| {
                failure(
                    if error.kind() == io::ErrorKind::AlreadyExists {
                        TrashRestoreIssue::Conflict
                    } else {
                        TrashRestoreIssue::Unavailable
                    },
                    &self.original,
                    // Its code tells a missing right, for an administrator to try.
                    format!("stage=rename_payload: {error}"),
                )
            })?;
        forget(&self.metadata, &self.metadata_path);
        let rights = super::windows_inherited_rights::inherit(self.payload, &self.destination);
        if let Err(error) = &rights {
            log::warn!(target: "oxyde::trash_restore", "stage=rights path={:?} error={error}", self.original);
        }
        Ok(rights.is_ok())
    }
    /// Whether the user may not put it back.
    fn closed(&self, closed: &dyn Fn(ProtectedChange<'_>) -> bool) -> bool {
        let Some(folder) = self.original.parent() else {
            return false;
        };
        closed(match self.payload.metadata() {
            Ok(metadata) if metadata.is_dir() => ProtectedChange::AddFolder { folder },
            _ => ProtectedChange::AddFile { folder },
        })
    }
    /// As `restore`, where only an administrator may put it back.
    fn restore_as(self, side: &dyn Administrator) -> Result<(), String> {
        let wanted = self
            .destination
            .resolved_path(&self.original)
            .map_err(|error| error.to_string())?;
        let found = |path: &Path, parents: &HeldParents| -> io::Result<Option<FileIdentity>> {
            match super::platform().track_source_item(parents.directory(), path) {
                Ok(file) => super::platform().file_identity(&file).map(Some),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        };
        let conflict = || {
            let detail = "stage=administrator: the name is taken";
            failure(TrashRestoreIssue::Conflict, &self.original, detail).to_string()
        };
        let unavailable =
            |error: io::Error| failure(TrashRestoreIssue::Unavailable, &self.original, error);
        let destination = &self.destination;
        if found(&wanted, destination)
            .map_err(|error| unavailable(error).to_string())?
            .is_some()
        {
            return Err(conflict());
        }
        let proof = super::platform()
            .file_identity(&self.payload)
            .map_err(|error| unavailable(error).to_string())?;
        // Held for a rename, it shares none with Windows.
        drop(self.payload);
        let made = match side.restore(&self.source, &wanted) {
            // Its last answer never came, but the item is there.
            Err(AdministratorError::Lost(detail)) if matches!(found(&wanted, destination), Ok(Some(found)) if found == proof) =>
            {
                log::warn!(target: "oxyde::trash_restore", "stage=administrator restored without an answer: {detail}");
                wanted.clone()
            }
            Err(AdministratorError::Failed(error)) => return Err(unavailable(error).to_string()),
            Err(error) => return Err(error.to_string()),
            Ok(made) => made,
        };
        if made.file_name() != wanted.file_name() {
            // Taken meanwhile, and numbered by Windows: it goes back to the bin.
            side.restore(&made, &self.source)
                .map_err(|error| error.to_string())?;
            return Err(conflict());
        }
        // Between the two, only the user could have put another item in their own bin.
        if !matches!(found(&wanted, destination), Ok(Some(found)) if found == proof) {
            return Err(
                unavailable(io::Error::other("not found once restored as administrator"))
                    .to_string(),
            );
        }
        forget(&self.metadata, &self.metadata_path);
        Ok(())
    }
}
/// Restoration has succeeded. Failure of sidecar cleanup must not report that the payload is
/// still in the bin or trigger another name-based move.
fn forget(metadata: &File, path: &Path) {
    if let Err(error) = super::platform().remove_copied_file(metadata, path) {
        log::warn!(
            "Restored, but trash metadata {} remains: {error}",
            path.display()
        );
    }
}
/// Selections held at once. Each keeps files and two parent chains open, and
/// thousands would cross the handle threshold that refuses parser workers.
const BATCH: usize = 64;

/// An error about `Rights` comes once all the items are back.
pub(super) fn restore(items: Vec<trash::TrashItem>) -> Result<(), String> {
    let mut kept = None;
    let mut folders = Folders::default();
    // Preflight every selected pair before starting a batch, without keeping
    // the checks open. Each chunk is checked again just before its moves, which
    // is enough for a single one, and each native rename remains exclusive if a
    // destination appears meanwhile.
    if items.len() > BATCH {
        for item in &items {
            Selection::new_in(item, &mut folders).map_err(|error| error.to_string())?;
        }
    }
    for chunk in items.chunks(BATCH) {
        let selected = chunk
            .iter()
            .map(|item| Selection::new_in(item, &mut folders))
            .collect::<io::Result<Vec<_>>>()
            .map_err(|error| error.to_string())?;
        for item in selected {
            let original = item.original.clone();
            let rights = item
                .restore(&mut || Ok(()))
                .map_err(|error| error.to_string())?;
            if !rights {
                kept.get_or_insert(original);
            }
        }
    }
    kept.map_or(Ok(()), |path| Err(without_rights(&path)))
}

/// What is said of an item that came back with rights of the bin.
fn without_rights(path: &Path) -> String {
    let detail = "the rights of its folder could not be given";
    failure(TrashRestoreIssue::Rights, path, detail).to_string()
}

pub(super) fn restore_item_as(
    item: &trash::TrashItem,
    side: &dyn Administrator,
) -> Result<(), String> {
    Selection::new(item)
        .map_err(|error| error.to_string())?
        .restore_as(side)
}

/// An administrator, and whether the user's rights refuse a change it could make.
type Agreed<'a> = (
    &'a dyn Administrator,
    &'a dyn Fn(ProtectedChange<'_>) -> bool,
);

/// Tells the journal which items are back, and which without all the rights of their folder.
pub(super) fn restore_history(
    items: Vec<trash::TrashItem>,
    journal: &[crate::models::transaction::HistoryDeletedItem],
    agreed: Option<Agreed<'_>>,
) -> Result<(), String> {
    use crate::models::error::history_delete_failure as history_failure;
    use crate::models::transaction::HistoryDeletedItem;
    use crate::utils::path_text::decode;
    // The recorded object among the items, still the one the journal names.
    let recorded = |entry: &HistoryDeletedItem,
                    item: &trash::TrashItem,
                    folders: &mut Folders|
     -> Result<Option<Selection>, String> {
        let expected = entry
            .identity
            .ok_or_else(|| history_failure(&entry.path, false).to_string())?;
        let candidate = Selection::new_in(item, folders).map_err(|error| error.to_string())?;
        let matches = expected
            .matches(&candidate.payload)
            .map_err(|_| history_failure(&entry.path, false).to_string())?;
        Ok(matches.then_some(candidate))
    };
    let mut by_path: HashMap<String, Vec<&trash::TrashItem>> = HashMap::new();
    for item in &items {
        let path = normalized(&item.original_path());
        by_path.entry(path).or_default().push(item);
    }
    let mut folders = Folders::default();
    let mut selected = Vec::new();
    for entry in journal.iter().filter(|entry| !entry.is_restored()) {
        let identity = entry
            .identity
            .ok_or_else(|| history_failure(&entry.path, false).to_string())?;
        let path = decode(&entry.path);
        // Put back by an administrator whose answer never came.
        if at_home(&path, identity, &mut folders.original) {
            entry.set_restored(true);
            continue;
        }
        let mut matching = Vec::new();
        let mut unreadable = None;
        let candidates = by_path.get(&normalized(&path));
        for &item in candidates.into_iter().flatten() {
            match recorded(entry, item, &mut folders) {
                Ok(Some(_)) => matching.push(item),
                Ok(None) => {}
                // Another item deleted from the same place may be in use, or damaged: it
                // only matters when the recorded one is not found.
                Err(error) => {
                    unreadable.get_or_insert(error);
                }
            }
        }
        match (matching.as_slice(), unreadable) {
            (&[item], _) => selected.push((entry, item)),
            (&[], Some(error)) => return Err(error),
            _ => return Err(history_failure(&entry.path, true).to_string()),
        }
    }
    for chunk in selected.chunks(BATCH) {
        let mut prepared = Vec::with_capacity(chunk.len());
        for (entry, item) in chunk {
            let selection = recorded(entry, item, &mut folders)?
                .ok_or_else(|| history_failure(&entry.path, true).to_string())?;
            prepared.push((entry, selection));
        }
        for (entry, item) in prepared {
            let rights = match agreed.filter(|(_, closed)| item.closed(closed)) {
                // The Shell gives the rights of the folder itself.
                Some((side, _)) => item.restore_as(side).map(|()| true)?,
                None => item
                    .restore(&mut || Ok(()))
                    .map_err(|error| error.to_string())?,
            };
            entry.set_rights_left(!rights);
            entry.set_restored(true);
        }
    }
    Ok(())
}

/// Whether the item recorded as `identity` is at `path`.
fn at_home(
    path: &Path,
    identity: crate::models::transaction::HistoryFileIdentity,
    folder: &mut SharedParents,
) -> bool {
    let found = folder.of(path).and_then(|parents| {
        let path = parents.resolved_path(path)?;
        super::platform().track_source_item(parents.directory(), &path)
    });
    found.is_ok_and(|found| identity.matches(&found).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn metadata(original: &Path, version: u64) -> Vec<u8> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<_> = original.as_os_str().encode_wide().chain([0]).collect();
        let mut bytes = version.to_le_bytes().to_vec();
        bytes.resize(24, 0);
        if version == 2 {
            bytes.extend_from_slice(&(wide.len() as u32).to_le_bytes());
        }
        for unit in wide {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        if version == 1 {
            bytes.resize(544, 0);
        }
        bytes
    }
    struct Fixture {
        _root: tempfile::TempDir,
        source: PathBuf,
        sidecar: PathBuf,
        original: PathBuf,
        item: trash::TrashItem,
    }
    impl Fixture {
        fn new(name: &str, version: u64) -> Self {
            let root = tempfile::tempdir().unwrap();
            let bin = root.path().join("$Recycle.Bin/test-user");
            let destination = root.path().join("original");
            fs::create_dir_all(&bin).unwrap();
            fs::create_dir(&destination).unwrap();
            let source = bin.join(format!(
                "$Rfixture{}",
                Path::new(name)
                    .extension()
                    .map(|s| format!(".{}", s.to_string_lossy()))
                    .unwrap_or_default()
            ));
            let sidecar = source.with_file_name(
                source
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .replacen("$R", "$I", 1),
            );
            let original = destination.join(name);
            fs::write(&source, b"selected contents").unwrap();
            fs::write(&sidecar, metadata(&original, version)).unwrap();
            let item = trash::TrashItem {
                id: source.clone().into_os_string(),
                name: original.file_name().unwrap().to_owned(),
                original_parent: destination,
                time_deleted: 0,
            };
            Self {
                _root: root,
                source,
                sidecar,
                original,
                item,
            }
        }
        fn select(&self) -> Selection {
            Selection::new(&self.item).unwrap()
        }
        fn preserved(&self) {
            assert!(self.source.exists());
            assert!(self.sidecar.exists());
        }
    }
    fn journal(fixture: &Fixture) -> crate::models::transaction::HistoryDeletedItem {
        let proof = crate::models::transaction::HistoryFileIdentity::from_file(
            &File::open(&fixture.source).unwrap(),
        )
        .unwrap();
        crate::models::transaction::HistoryDeletedItem::new(
            fixture.original.to_string_lossy().into_owned(),
            Some(proof),
        )
    }
    #[test]
    fn delete_history_restore_refuses_a_unique_later_item_with_the_same_original_path() {
        let fixture = Fixture::new("selected.txt", 2);
        let entry = journal(&fixture);
        let saved = fixture._root.path().join("original-payload");
        fs::rename(&fixture.source, &saved).unwrap();
        fs::write(&fixture.source, b"selected contents").unwrap();
        let error = restore_history(
            vec![fixture.item.clone()],
            std::slice::from_ref(&entry),
            None,
        )
        .unwrap_err();
        assert_eq!(
            crate::models::error::HistoryDeleteFailure::from_message(&error),
            Some(true)
        );
        fixture.preserved();
        assert!(!entry.is_restored());
        assert!(!fixture.original.exists());
        assert_eq!(fs::read(saved).unwrap(), b"selected contents");
    }
    #[test]
    fn delete_history_restore_finds_the_recorded_object_among_matching_original_names() {
        let first = Fixture::new("selected.txt", 2);
        let second = Fixture::new("selected.txt", 2);
        let entry = journal(&first);
        let mut other = second.item.clone();
        other.original_parent = first.item.original_parent.clone();
        fs::write(&second.sidecar, metadata(&first.original, 2)).unwrap();
        restore_history(
            vec![other, first.item.clone()],
            std::slice::from_ref(&entry),
            None,
        )
        .unwrap();
        assert!(entry.is_restored());
        assert!(!first.source.exists());
        assert!(!first.sidecar.exists());
        second.preserved();
        assert_eq!(fs::read(&first.original).unwrap(), b"selected contents");
    }
    #[test]
    fn delete_history_restore_finds_a_name_that_is_not_unicode() {
        use std::os::windows::ffi::OsStringExt;
        let mut fixture = Fixture::new("selected.txt", 2);
        let units: Vec<_> = "caf".encode_utf16().chain([0xD800]).collect();
        fixture.item.name = std::ffi::OsString::from_wide(&units);
        fixture.original = fixture.item.original_path();
        fs::write(&fixture.sidecar, metadata(&fixture.original, 2)).unwrap();
        let mut entry = journal(&fixture);
        entry.path = crate::utils::path_text::encode(&fixture.original);
        let entries = std::slice::from_ref(&entry);
        restore_history(vec![fixture.item.clone()], entries, None).unwrap();
        assert!(entry.is_restored());
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        // Already at its place, as an administrator who did not answer left it.
        entry.set_restored(false);
        restore_history(Vec::new(), entries, None).unwrap();
        assert!(entry.is_restored());
    }
    #[test]
    fn delete_history_restore_goes_on_past_an_unreadable_item_of_the_same_original_path() {
        use std::os::windows::fs::OpenOptionsExt;
        let first = Fixture::new("selected.txt", 2);
        let second = Fixture::new("selected.txt", 2);
        let entry = journal(&first);
        let mut other = second.item.clone();
        other.original_parent = first.item.original_parent.clone();
        fs::write(&second.sidecar, metadata(&first.original, 2)).unwrap();
        let in_use = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&second.source)
            .unwrap();
        let entries = std::slice::from_ref(&entry);
        // Alone, it may be the recorded one: its own error is told.
        let error = restore_history(vec![other.clone()], entries, None).unwrap_err();
        assert_eq!(
            TrashRestoreFailure::from_message(&error),
            Some(TrashRestoreIssue::Unavailable)
        );
        assert!(!entry.is_restored());
        restore_history(vec![other, first.item.clone()], entries, None).unwrap();
        assert!(entry.is_restored());
        assert_eq!(fs::read(&first.original).unwrap(), b"selected contents");
        drop(in_use);
        second.preserved();
    }
    #[test]
    fn delete_history_restore_refuses_two_items_of_the_recorded_identity() {
        let first = Fixture::new("selected.txt", 2);
        let entry = journal(&first);
        let linked = first.source.with_file_name("$Rlinked.txt");
        fs::hard_link(&first.source, &linked).unwrap();
        fs::copy(&first.sidecar, linked.with_file_name("$Ilinked.txt")).unwrap();
        let mut other = first.item.clone();
        other.id = linked.into_os_string();
        let items = vec![first.item.clone(), other];
        let error = restore_history(items, std::slice::from_ref(&entry), None).unwrap_err();
        assert_eq!(
            crate::models::error::HistoryDeleteFailure::from_message(&error),
            Some(true)
        );
        first.preserved();
        assert!(!first.original.exists());
    }
    #[test]
    fn delete_history_restore_tracks_partial_results_and_keeps_retries_safe() {
        let first = Fixture::new("first.txt", 2);
        let second = Fixture::new("second.txt", 2);
        let entries = [journal(&first), journal(&second)];
        let clone = entries.clone();
        fs::write(&second.original, b"independent contents").unwrap();
        let error = restore_history(
            vec![first.item.clone(), second.item.clone()],
            &entries,
            None,
        )
        .unwrap_err();
        assert_eq!(
            TrashRestoreFailure::from_message(&error),
            Some(TrashRestoreIssue::Conflict)
        );
        assert!(clone[0].is_restored());
        assert!(!clone[1].is_restored());
        second.preserved();
        assert_eq!(fs::read(&second.original).unwrap(), b"independent contents");
        fs::remove_file(&second.original).unwrap();
        restore_history(vec![first.item.clone(), second.item.clone()], &clone, None).unwrap();
        assert!(entries
            .iter()
            .all(crate::models::transaction::HistoryDeletedItem::is_restored));
        assert_eq!(fs::read(&first.original).unwrap(), b"selected contents");
        assert_eq!(fs::read(&second.original).unwrap(), b"selected contents");
        restore_history(Vec::new(), &entries, None).unwrap();
    }
    #[test]
    fn an_administrator_puts_back_the_very_item_and_nothing_over_another() {
        let side = super::super::windows_administrator::unelevated_side();
        let refused = |_: ProtectedChange<'_>| true;
        let allowed = |_: ProtectedChange<'_>| false;
        let fixture = Fixture::new("notes.txt", 2);
        let entry = journal(&fixture);
        let restore = |closed: &dyn Fn(ProtectedChange<'_>) -> bool| {
            restore_history(
                vec![fixture.item.clone()],
                std::slice::from_ref(&entry),
                Some((&*side, closed)),
            )
        };
        fs::write(&fixture.original, b"independent contents").unwrap();
        let error = restore(&refused).unwrap_err();
        assert_eq!(
            TrashRestoreFailure::from_message(&error),
            Some(TrashRestoreIssue::Conflict)
        );
        fixture.preserved();
        assert!(!entry.is_restored());
        assert_eq!(
            fs::read(&fixture.original).unwrap(),
            b"independent contents"
        );
        fs::remove_file(&fixture.original).unwrap();
        restore(&refused).unwrap();
        assert!(entry.is_restored());
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        assert!(!fixture.source.exists() && !fixture.sidecar.exists());

        // Where the user may, their own rights do it.
        let own = Fixture::new("own.txt", 2);
        restore_history(
            vec![own.item.clone()],
            &[journal(&own)],
            Some((&*side, &allowed)),
        )
        .unwrap();
        assert_eq!(fs::read(&own.original).unwrap(), b"selected contents");
    }
    #[test]
    fn an_administrator_puts_back_a_folder_with_what_it_holds() {
        let side = super::super::windows_administrator::unelevated_side();
        let fixture = Fixture::new("folder", 2);
        fs::remove_file(&fixture.source).unwrap();
        fs::create_dir(&fixture.source).unwrap();
        fs::write(fixture.source.join("inside.txt"), b"inside").unwrap();
        fixture.select().restore_as(&*side).unwrap();
        assert_eq!(
            fs::read(fixture.original.join("inside.txt")).unwrap(),
            b"inside"
        );
        assert!(!fixture.source.exists() && !fixture.sidecar.exists());
    }
    /// Puts back what it is given, then stops answering.
    struct Lost(std::sync::Arc<dyn Administrator>);
    impl Administrator for Lost {
        fn restore(&self, item: &Path, path: &Path) -> Result<PathBuf, AdministratorError> {
            self.0.restore(item, path)?;
            Err(AdministratorError::Lost("no answer".into()))
        }
        fn create_folder(&self, _: &Path) -> Result<PathBuf, AdministratorError> {
            unreachable!()
        }
        fn create_file(&self, _: &Path, _: Option<&Path>) -> Result<PathBuf, AdministratorError> {
            unreachable!()
        }
        fn rename(&self, _: &Path, _: &Path, _: bool) -> Result<PathBuf, AdministratorError> {
            unreachable!()
        }
        fn remove_empty_folder(&self, _: &Path) -> Result<(), AdministratorError> {
            unreachable!()
        }
        fn copy_files(
            &self,
            _: Vec<super::super::ProtectedCopy>,
            _: &std::sync::Arc<super::super::BatchControl>,
        ) -> Vec<super::super::BatchOutcome> {
            unreachable!()
        }
        fn remove_files(
            &self,
            _: Vec<super::super::ProtectedRemoval>,
            _: &std::sync::Arc<super::super::BatchControl>,
        ) -> Vec<super::super::BatchOutcome> {
            unreachable!()
        }
        fn replace_file(&self, _: &Path, _: &Path) -> Result<(), AdministratorError> {
            unreachable!()
        }
    }
    #[test]
    fn an_item_put_back_without_an_answer_is_restored() {
        let side = Lost(super::super::windows_administrator::unelevated_side());
        let fixture = Fixture::new("notes.txt", 2);
        fixture.select().restore_as(&side).unwrap();
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        assert!(!fixture.source.exists() && !fixture.sidecar.exists());

        // Told too late: the next Undo finds it there.
        let late = Fixture::new("late.txt", 2);
        let entry = journal(&late);
        fs::rename(&late.source, &late.original).unwrap();
        restore_history(vec![late.item.clone()], std::slice::from_ref(&entry), None).unwrap();
        assert!(entry.is_restored());
        assert_eq!(fs::read(&late.original).unwrap(), b"selected contents");
    }
    #[test]
    fn native_restore_preserves_object_streams_and_shortcut_names_in_both_formats() {
        use crate::models::transaction::HistoryFileIdentity;
        for version in [1, 2] {
            for name in ["école.txt", "école.lnk", "école.url"] {
                let fixture = Fixture::new(name, version);
                let ads = format!("{}:fixture", fixture.source.display());
                fs::write(&ads, b"alternate stream").unwrap();
                let proof =
                    HistoryFileIdentity::from_file(&File::open(&fixture.source).unwrap()).unwrap();
                // Simulate a Shell display name with the shortcut extension hidden.
                if name.ends_with(".lnk") || name.ends_with(".url") {
                    fs::write(
                        &fixture.sidecar,
                        metadata(&fixture.original.with_extension(""), version),
                    )
                    .unwrap();
                }
                restore(vec![fixture.item.clone()]).unwrap();
                assert!(!fixture.source.exists());
                assert!(!fixture.sidecar.exists());
                assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
                assert_eq!(
                    fs::read(format!("{}:fixture", fixture.original.display())).unwrap(),
                    b"alternate stream"
                );
                assert!(proof
                    .matches(&File::open(&fixture.original).unwrap())
                    .unwrap());
            }
        }
    }
    #[test]
    fn native_restore_keeps_existing_and_concurrently_created_destinations() {
        for directory in [false, true] {
            for concurrent in [false, true] {
                let fixture = Fixture::new("selected.txt", 2);
                let make_destination = || {
                    if directory {
                        fs::create_dir(&fixture.original).unwrap();
                    }
                    let witness = if directory {
                        fixture.original.join("witness.txt")
                    } else {
                        fixture.original.clone()
                    };
                    fs::write(witness, b"independent contents").unwrap();
                };
                if !concurrent {
                    make_destination();
                }
                let selected = fixture.select();
                let error = selected
                    .restore(&mut || {
                        if concurrent {
                            make_destination();
                        }
                        Ok(())
                    })
                    .unwrap_err();
                assert_eq!(
                    TrashRestoreFailure::from_message(&error.to_string()),
                    Some(TrashRestoreIssue::Conflict)
                );
                fixture.preserved();
                let witness = if directory {
                    fixture.original.join("witness.txt")
                } else {
                    fixture.original.clone()
                };
                assert_eq!(fs::read(witness).unwrap(), b"independent contents");
            }
        }
    }
    #[test]
    fn native_restore_retains_payload_and_metadata_until_publication() {
        let fixture = Fixture::new("selected.txt", 2);
        let selected = fixture.select();
        selected
            .restore(&mut || {
                for source in [&fixture.source, &fixture.sidecar] {
                    assert!(fs::rename(source, source.with_extension("displaced")).is_err());
                    assert!(fs::write(source, b"replacement").is_err());
                    assert!(fs::remove_file(source).is_err());
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        assert!(!fixture.sidecar.exists());
    }
    #[test]
    fn native_restore_rejects_changed_malformed_oversized_or_foreign_metadata() {
        for mode in 0..4 {
            let fixture = Fixture::new("selected.txt", 2);
            let mut item = fixture.item.clone();
            let bytes = match mode {
                0 => metadata(&fixture.original.with_file_name("independent.txt"), 2),
                1 => vec![0; 24],
                2 => vec![0; 128 * 1024 + 1],
                _ => {
                    item.id = fixture._root.path().join("$Rforeign.txt").into_os_string();
                    fs::write(Path::new(&item.id), b"independent contents").unwrap();
                    fs::write(
                        fixture._root.path().join("$Iforeign.txt"),
                        metadata(&fixture.original, 2),
                    )
                    .unwrap();
                    metadata(&fixture.original, 2)
                }
            };
            fs::write(&fixture.sidecar, &bytes).unwrap();
            assert!(restore(vec![item]).is_err());
            fixture.preserved();
            assert!(!fixture.original.exists());
            assert_eq!(fs::read(&fixture.sidecar).unwrap(), bytes);
        }
    }
    #[test]
    fn native_restore_moves_a_directory_or_junction_entry_without_traversal() {
        use super::super::windows_reparse_tests::junction;
        for reparse in [false, true] {
            let fixture = Fixture::new("selected", 2);
            fs::remove_file(&fixture.source).unwrap();
            let external = fixture._root.path().join("external");
            fs::create_dir(&external).unwrap();
            let witness = external.join("witness.txt");
            fs::write(&witness, b"independent contents").unwrap();
            if reparse {
                junction(&fixture.source, &external);
            } else {
                fs::create_dir(&fixture.source).unwrap();
                fs::write(fixture.source.join("child"), b"child").unwrap();
            }
            restore(vec![fixture.item.clone()]).unwrap();
            assert!(!fixture.source.exists());
            assert!(!fixture.sidecar.exists());
            if reparse {
                fs::remove_dir(&fixture.original).unwrap();
            } else {
                assert_eq!(fs::read(fixture.original.join("child")).unwrap(), b"child");
            }
            assert_eq!(fs::read(witness).unwrap(), b"independent contents");
        }
    }
    #[test]
    fn native_restore_uses_the_retained_destination_despite_junction_retargeting() {
        use super::super::windows_reparse_tests::{junction, Retarget};
        let fixture = Fixture::new("selected.txt", 2);
        let alias = fixture._root.path().join("alias");
        let foreign = fixture._root.path().join("foreign");
        let template = fixture._root.path().join("template");
        fs::create_dir(&foreign).unwrap();
        junction(&alias, fixture.original.parent().unwrap());
        junction(&template, &foreign);
        let retarget = Retarget::new(&alias, &template);
        let mut item = fixture.item.clone();
        item.original_parent = alias.clone();
        fs::write(&fixture.sidecar, metadata(&item.original_path(), 2)).unwrap();
        Selection::new(&item)
            .unwrap()
            .restore(&mut || {
                retarget.apply();
                Ok(())
            })
            .unwrap();
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        assert!(!foreign.join("selected.txt").exists());
        drop(retarget);
        fs::remove_dir(alias).unwrap();
        fs::remove_dir(template).unwrap();
    }
    #[test]
    fn native_restore_preserves_the_pair_if_the_original_parent_is_missing() {
        let fixture = Fixture::new("selected.txt", 2);
        fs::remove_dir(fixture.original.parent().unwrap()).unwrap();
        let error = restore(vec![fixture.item.clone()]).unwrap_err();
        assert_eq!(
            TrashRestoreFailure::from_message(&error),
            Some(TrashRestoreIssue::Unavailable)
        );
        fixture.preserved();
        assert!(!fixture.original.parent().unwrap().exists());
    }
    #[test]
    fn native_restore_reports_success_when_only_metadata_cleanup_is_refused() {
        let fixture = Fixture::new("selected.txt", 2);
        let mut selection = Selection::new(&fixture.item).unwrap();
        // Without the right to delete.
        selection.metadata = fs::File::open(&fixture.sidecar).unwrap();
        selection.restore(&mut || Ok(())).unwrap();
        assert!(!fixture.source.exists());
        assert!(fixture.sidecar.exists());
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
    }
    #[test]
    fn native_restore_takes_read_only_metadata_and_leaves_its_other_name() {
        let fixture = Fixture::new("selected.txt", 2);
        let linked = fixture._root.path().join("independent-metadata-link");
        fs::hard_link(&fixture.sidecar, &linked).unwrap();
        let original_bytes = fs::read(&linked).unwrap();
        let mut permissions = fs::metadata(&linked).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&linked, permissions.clone()).unwrap();
        let result = restore(vec![fixture.item.clone()]);
        let readonly = fs::metadata(&linked).unwrap().permissions().readonly();
        permissions.set_readonly(false);
        fs::set_permissions(&linked, permissions).unwrap();
        result.unwrap();
        assert!(readonly);
        assert!(!fixture.source.exists());
        assert!(!fixture.sidecar.exists());
        assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
        assert_eq!(fs::read(linked).unwrap(), original_bytes);
    }
    #[test]
    fn native_restore_preflights_and_restores_a_batch_larger_than_one_chunk() {
        let fixtures: Vec<_> = (0..=BATCH)
            .map(|index| Fixture::new(&format!("item-{index}.txt"), 2))
            .collect();
        let items: Vec<_> = fixtures
            .iter()
            .map(|fixture| fixture.item.clone())
            .collect();
        fs::write(&fixtures[BATCH].sidecar, b"invalid").unwrap();
        assert!(restore(items.clone()).is_err());
        fixtures.iter().for_each(Fixture::preserved);
        fs::write(
            &fixtures[BATCH].sidecar,
            metadata(&fixtures[BATCH].original, 2),
        )
        .unwrap();
        restore(items).unwrap();
        for fixture in &fixtures {
            assert_eq!(fs::read(&fixture.original).unwrap(), b"selected contents");
            assert!(!fixture.sidecar.exists());
        }
        let entries: Vec<_> = (0..=BATCH)
            .map(|index| Fixture::new(&format!("entry-{index}.txt"), 2))
            .collect();
        let recorded: Vec<_> = entries.iter().map(journal).collect();
        let items = entries.iter().map(|fixture| fixture.item.clone()).collect();
        restore_history(items, &recorded, None).unwrap();
        assert!(recorded
            .iter()
            .all(crate::models::transaction::HistoryDeletedItem::is_restored));
        assert!(entries.iter().all(|fixture| fixture.original.exists()));
    }
    #[test]
    fn native_restore_preflights_the_whole_batch_without_touching_the_real_bin() {
        let first = Fixture::new("first.txt", 2);
        let second = Fixture::new("second.txt", 2);
        fs::write(&second.sidecar, b"invalid").unwrap();
        assert!(restore(vec![first.item.clone(), second.item.clone()]).is_err());
        first.preserved();
        second.preserved();
        assert!(!first.original.exists());
    }
}
