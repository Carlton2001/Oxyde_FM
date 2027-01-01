//! Root-item receipts for Delete history; Shell lookup is still path based.
use super::ShellDeleteOutcome;
use crate::models::transaction::HistoryFileIdentity;
#[cfg(test)]
use crate::systems::path_parents::HeldParents;
use crate::systems::path_parents::SharedParents;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::core::{implement, Error, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, S_OK};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Shell::*;
mod batch;
#[path = "windows_shell_delete_tracked/effects.rs"]
mod effects;
pub(super) use batch::run_files;

struct Apartment;
impl Apartment {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            OleInitialize(None)?;
        }
        Ok(Self)
    }
}

#[cfg(test)]
#[path = "windows_shell_delete_tracked/tests/partial_effects.rs"]
mod partial_effect_tests;
#[cfg(test)]
#[path = "windows_shell_delete_tracked/tests/root_alias.rs"]
mod root_alias_tests;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

#[derive(Default)]
struct Receipt {
    /// The item is sent to the Recycle Bin rather than deleted.
    recycle: bool,
    preflight: bool,
    /// This item's own check refused it; a batch retries the siblings it aborted.
    refused: bool,
    /// The root as the Shell reported it, when not in the selected form.
    root_alias: Option<IShellItem>,
    completed: bool,
    error: Option<String>,
    effects: effects::Effects,
    payload: Option<PathBuf>,
    proof_time: std::time::Duration,
}
impl Receipt {
    fn fail(&mut self, error: String) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }
    fn post(&mut self, result: HRESULT) {
        // A completed native recycle/remove can report that the Shell should
        // not traverse children (also observed for files), rather than S_OK.
        // Do not accept all nonnegative HRESULTs: skips/pending are not receipts.
        if self.preflight && matches!(result, S_OK | COPYENGINE_S_DONT_PROCESS_CHILDREN) {
            self.completed = true;
        } else {
            self.fail(format!(
                "Windows did not confirm deletion of the selected item (0x{:08X})",
                result.0 as u32
            ));
        }
    }
    fn outcome(&mut self, result: windows::core::Result<()>, aborted: bool) -> ShellDeleteOutcome {
        // A recycled item has its place in the Recycle Bin; without it, Windows destroyed it.
        let destroyed = self.recycle && self.completed && self.payload.is_none();
        if destroyed {
            self.fail(format!(
                "Windows deleted the item permanently instead of recycling it (0x{:08X})",
                COPYENGINE_E_RECYCLE_FORCE_NUKE.0 as u32
            ));
        }
        if let Err(error) = result {
            self.fail(error.to_string());
        }
        if aborted {
            self.fail("Deletion was aborted".into());
        }
        if !self.completed && self.error.is_none() {
            self.fail("Windows did not provide a completion receipt for the selected item".into());
        }
        let untracked = self.effects.untracked();
        if let Some(error) = self
            .error
            .as_mut()
            .filter(|_| !self.completed && untracked > 0)
        {
            error.push_str(&format!(
                "; {untracked} items inside were not tracked and may be deleted"
            ));
        }
        ShellDeleteOutcome {
            completed: self.completed,
            error: self.error.take(),
            effects: self.effects.take(self.completed, self.payload.as_deref()),
            destroyed,
        }
    }
}

/// The Shell announces before deleting whether it can recycle the item; a volume
/// without a Recycle Bin (network share, SUBST drive) never gets that flag.
fn refuses_recycling(recycle: bool, flags: u32) -> bool {
    recycle && flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0
}

/// Two paths open the same object, links themselves not followed.
fn same_object(first: &Path, second: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let open = |path: &Path| {
        std::fs::OpenOptions::new()
            .access_mode(0)
            .share_mode(7)
            // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
            .custom_flags(0x02000000 | 0x00200000)
            .open(path)
            .and_then(|file| super::platform().file_identity(&file))
    };
    matches!((open(first), open(second)), (Ok(first), Ok(second)) if first == second)
}

fn check_source(
    path: &Path,
    proof: Option<HistoryFileIdentity>,
    folder: &mut SharedParents,
) -> Result<(), String> {
    let Some(proof) = proof else {
        return Ok(());
    };
    let mut check = || -> std::io::Result<bool> {
        let parents = folder.of(path)?;
        let file = super::platform()
            .track_source_item(parents.directory(), &parents.resolved_path(path)?)?;
        proof.matches(&file)
    };
    if check().unwrap_or(false) {
        Ok(())
    } else {
        Err(crate::models::error::SourceSelectionFailure {
            special: false,
            changed: true,
            path: path.to_string_lossy().into_owned(),
        }
        .to_string())
    }
}

#[implement(IFileOperationProgressSink)]
struct DeleteSink {
    root: IShellItem,
    path: PathBuf,
    proof: Option<HistoryFileIdentity>,
    receipt: Rc<RefCell<Receipt>>,
    /// The guards the files of a batch share, for as long as it runs.
    folder: Rc<RefCell<SharedParents>>,
    control: Option<super::ShellDeleteControl>,
}
impl DeleteSink_Impl {
    fn checkpoint(&self) -> windows::core::Result<()> {
        if let Some(control) = &self.control {
            control.follow_turbo();
            loop {
                if control.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(self.record_failure("Operation cancelled".into()));
                }
                if !control.pause.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        Ok(())
    }
    fn root_item(&self, item: &Ref<IShellItem>) -> windows::core::Result<bool> {
        let item = item.ok()?;
        if unsafe { item.Compare(&self.root, SICHINT_CANONICAL.0 as u32)? } == 0 {
            return Ok(true);
        }
        let receipt = self.receipt.borrow();
        Ok(match &receipt.root_alias {
            Some(alias) => (unsafe { item.Compare(alias, SICHINT_CANONICAL.0 as u32)? }) == 0,
            None => false,
        })
    }
    /// Before its preflight, the root can come under another form (SUBST or
    /// mapped drive, path through a junction): the same opened object.
    fn root_alias(&self, item: &Ref<IShellItem>) -> windows::core::Result<bool> {
        let shell_item = item.ok()?;
        let reported = unsafe { shell_item.GetDisplayName(SIGDN_FILESYSPATH) }?;
        let path = unsafe { reported.to_string() }.map(PathBuf::from);
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(reported.0.cast())) };
        let Ok(path) = path else { return Ok(false) };
        if !same_object(&path, &self.path) {
            return Ok(false);
        }
        self.receipt.borrow_mut().root_alias = Some(shell_item.clone());
        Ok(true)
    }
    fn record_failure(&self, error: String) -> Error {
        self.receipt.borrow_mut().fail(error);
        Error::from_hresult(E_ABORT)
    }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for DeleteSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        self.checkpoint()
    }
    fn FinishOperations(&self, result: HRESULT) -> windows::core::Result<()> {
        if result.is_err() {
            self.receipt
                .borrow_mut()
                .fail(Error::from_hresult(result).to_string());
        }
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        self.checkpoint()?;
        let preflight = self.receipt.borrow().preflight;
        let root = self
            .root_item(&item)
            .and_then(|root| Ok(root || (!preflight && self.root_alias(&item)?)))
            .map_err(|e| self.record_failure(e.to_string()))?;
        if root {
            let recycle = self.receipt.borrow().recycle;
            if refuses_recycling(recycle, flags) {
                // Keep the item: Windows would destroy it instead.
                return Err(self.record_failure(format!(
                    "Windows cannot move the item to the Recycle Bin (0x{:08X})",
                    COPYENGINE_E_RECYCLE_BIN_NOT_FOUND.0 as u32
                )));
            }
            let started = std::time::Instant::now();
            let checked = check_source(&self.path, self.proof, &mut self.folder.borrow_mut());
            self.receipt.borrow_mut().proof_time += started.elapsed();
            checked.map_err(|e| {
                self.receipt.borrow_mut().refused = true;
                self.record_failure(e)
            })?;
            self.receipt.borrow_mut().preflight = true;
        } else {
            let result = self.receipt.borrow_mut().effects.pre(&self.path, item);
            result.map_err(|e| self.record_failure(e))?;
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        result: HRESULT,
        payload: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        if self
            .root_item(&item)
            .map_err(|e| self.record_failure(e.to_string()))?
        {
            // Preserve the native completion before querying optional metadata.
            self.receipt.borrow_mut().post(result);
            let destination = if payload.ok().is_ok() {
                Some(effects::path(payload).map_err(|e| self.record_failure(e))?)
            } else {
                None
            };
            let mut receipt = self.receipt.borrow_mut();
            receipt.payload = destination;
        } else {
            let recorded = self
                .receipt
                .borrow_mut()
                .effects
                .post(item, result, payload);
            recorded.map_err(|e| self.record_failure(e))?;
        }
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        self.checkpoint()
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

fn base_flags(recycle: bool) -> FILEOPERATION_FLAGS {
    FILEOPERATION_FLAGS(u32::from(super::windows_shell_delete::operation_flags(
        recycle,
    )))
}

/// Directory trees stop at the first refusal so their descendant receipts stay exact.
fn flags(recycle: bool) -> FILEOPERATION_FLAGS {
    base_flags(recycle) | FOFX_EARLYFAILURE
}

fn delete(
    path: &Path,
    recycle: bool,
    proof: Option<HistoryFileIdentity>,
    control: Option<super::ShellDeleteControl>,
) -> ShellDeleteOutcome {
    // Validate literal names before initializing any native operation.
    let buffer = match super::windows_shell_delete::source_buffer(&[path.to_path_buf()]) {
        Ok(buffer) => buffer,
        Err(error) => {
            return ShellDeleteOutcome {
                completed: false,
                error: Some(error),
                effects: Vec::new(),
                destroyed: false,
            }
        }
    };
    let receipt = Rc::new(RefCell::new(Receipt {
        recycle,
        ..Default::default()
    }));
    if let Some(control) = &control {
        control.follow_turbo();
    }
    let result = (|| -> windows::core::Result<bool> {
        let _apartment = Apartment::new()?;
        unsafe {
            let root: IShellItem = SHCreateItemFromParsingName(PCWSTR(buffer.as_ptr()), None)?;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(flags(recycle))?;
            let sink: IFileOperationProgressSink = DeleteSink {
                root: root.clone(),
                path: path.to_path_buf(),
                proof,
                receipt: receipt.clone(),
                folder: Default::default(),
                control,
            }
            .into();
            // Observe the whole operation, including child deletions. Do not
            // also register the item sink: that duplicates root notifications.
            let cookie = operation.Advise(&sink)?;
            operation.DeleteItem(&root, None)?;
            // Completion receipts remain available even when PerformOperations fails.
            let performed = operation.PerformOperations();
            let aborted = operation.GetAnyOperationsAborted();
            let _ = operation.Unadvise(cookie);
            // Released before the apartment closes.
            receipt.borrow_mut().root_alias = None;
            performed?;
            Ok(aborted?.as_bool())
        }
    })();
    let aborted = result.as_ref().copied().unwrap_or(false);
    let outcome = receipt.borrow_mut().outcome(result.map(|_| ()), aborted);
    outcome
}

pub(super) fn run(
    path: &Path,
    recycle: bool,
    proof: Option<HistoryFileIdentity>,
) -> ShellDeleteOutcome {
    run_controlled(path, recycle, proof, None)
}

pub(super) fn run_controlled(
    path: &Path,
    recycle: bool,
    proof: Option<HistoryFileIdentity>,
    control: Option<super::ShellDeleteControl>,
) -> ShellDeleteOutcome {
    // A fresh STA avoids borrowing the Tokio worker's existing COM apartment.
    let path = path.to_path_buf();
    match std::thread::Builder::new()
        .name("oxyde-shell-delete".into())
        .spawn(move || delete(&path, recycle, proof, control))
    {
        Ok(thread) => thread.join().unwrap_or_else(|_| ShellDeleteOutcome {
            completed: false,
            error: Some("Windows deletion worker failed".into()),
            effects: Vec::new(),
            destroyed: false,
        }),
        Err(error) => ShellDeleteOutcome {
            completed: false,
            error: Some(error.to_string()),
            effects: Vec::new(),
            destroyed: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::windows::ffi::OsStrExt};
    use windows::Win32::Foundation::E_FAIL;

    fn item(path: &Path) -> IShellItem {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).unwrap() }
    }

    #[test]
    fn completed_root_survives_later_error_and_abort_but_skips_never_become_success() {
        for status in [S_OK, COPYENGINE_S_DONT_PROCESS_CHILDREN] {
            let mut receipt = Receipt {
                preflight: true,
                ..Default::default()
            };
            receipt.post(status);
            let outcome = receipt.outcome(Ok(()), false);
            assert!(outcome.completed);
            assert!(outcome.error.is_none());
            // A later error must still retain the completed root's receipt.
            let outcome = receipt.outcome(Err(Error::from_hresult(E_FAIL)), true);
            assert!(outcome.completed);
            assert!(outcome.error.is_some());
            let mut unchecked = Receipt::default();
            unchecked.post(status);
            assert!(!unchecked.outcome(Ok(()), false).completed);
        }
        for status in [
            E_FAIL,
            HRESULT(1),
            COPYENGINE_S_USER_IGNORED,
            COPYENGINE_S_PENDING_DELETE,
            COPYENGINE_S_PENDING,
            COPYENGINE_S_USER_RETRY,
            COPYENGINE_S_ALREADY_DONE,
            COPYENGINE_E_USER_CANCELLED,
            COPYENGINE_E_CANCELLED,
        ] {
            let mut receipt = Receipt {
                preflight: true,
                ..Default::default()
            };
            receipt.post(status);
            let outcome = receipt.outcome(Ok(()), false);
            assert!(!outcome.completed);
            assert!(outcome.error.is_some());
        }
        let mut receipt = Receipt::default();
        receipt.post(S_OK);
        assert!(!receipt.outcome(Ok(()), false).completed);
        assert!(Receipt::default().outcome(Ok(()), false).error.is_some());
    }

    #[test]
    fn native_sink_accepts_observed_recycle_status_for_unicode_files_and_directories() {
        std::thread::spawn(|| {
            let _apartment = Apartment::new().unwrap();
            for directory in [false, true] {
                let temp = tempfile::tempdir().unwrap();
                let path = temp.path().join(if directory {
                    "Dossier école"
                } else {
                    "Annuler école.txt"
                });
                if directory {
                    fs::create_dir(&path).unwrap();
                    fs::write(path.join("contenu.txt"), b"witness").unwrap();
                } else {
                    fs::write(&path, b"witness").unwrap();
                }
                let proof = {
                    let parents = HeldParents::new(&path).unwrap();
                    let file = super::super::platform()
                        .track_source_item(
                            parents.directory(),
                            &parents.resolved_path(&path).unwrap(),
                        )
                        .unwrap();
                    HistoryFileIdentity::from_file(&file).unwrap()
                };
                let root = item(&path);
                let child_or_sibling = if directory {
                    path.join("contenu.txt")
                } else {
                    let sibling = temp.path().join("other.txt");
                    fs::write(&sibling, b"other").unwrap();
                    sibling
                };
                let unrelated = item(&child_or_sibling);
                let receipt = Rc::new(RefCell::new(Receipt::default()));
                let sink: IFileOperationProgressSink = DeleteSink {
                    root: root.clone(),
                    path: path.clone(),
                    proof: Some(proof),
                    receipt: receipt.clone(),
                    folder: Default::default(),
                    control: None,
                }
                .into();
                unsafe {
                    sink.PreDeleteItem(0, &unrelated).unwrap();
                    sink.PostDeleteItem(0, &unrelated, COPYENGINE_S_DONT_PROCESS_CHILDREN, None)
                        .unwrap();
                    assert!(!receipt.borrow().completed);
                    sink.PreDeleteItem(0, &root).unwrap();
                    // Only a private rename: this test never touches the Recycle Bin.
                    fs::rename(&path, temp.path().join("saved")).unwrap();
                    sink.PostDeleteItem(0, &root, COPYENGINE_S_DONT_PROCESS_CHILDREN, None)
                        .unwrap();
                    sink.FinishOperations(S_OK).unwrap();
                }
                let outcome = receipt.borrow_mut().outcome(Ok(()), false);
                assert!(outcome.completed);
                assert!(outcome.error.is_none());
                let saved = temp.path().join("saved");
                let content = if directory {
                    saved.join("contenu.txt")
                } else {
                    saved
                };
                assert_eq!(fs::read(content).unwrap(), b"witness");
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn native_sink_ignores_other_items_and_keeps_root_receipt_after_rename_without_deletion() {
        std::thread::spawn(|| {
            let _apartment = Apartment::new().unwrap();
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("selected.txt");
            let other = temp.path().join("other.txt");
            fs::write(&path, "selected").unwrap();
            fs::write(&other, "witness").unwrap();
            let proof = HistoryFileIdentity::from_file(&fs::File::open(&path).unwrap()).unwrap();
            let root = item(&path);
            let sibling = item(&other);
            let callback_root = item(&path);
            let receipt = Rc::new(RefCell::new(Receipt::default()));
            let sink: IFileOperationProgressSink = DeleteSink {
                root: root.clone(),
                path: path.clone(),
                proof: Some(proof),
                receipt: receipt.clone(),
                folder: Default::default(),
                control: None,
            }
            .into();
            unsafe {
                sink.PreDeleteItem(0, &sibling).unwrap();
                sink.PostDeleteItem(0, &sibling, S_OK, None).unwrap();
                assert!(!receipt.borrow().completed);
                sink.PreDeleteItem(0, &callback_root).unwrap();
                fs::rename(&path, path.with_extension("saved")).unwrap();
                sink.PostDeleteItem(0, &callback_root, S_OK, None).unwrap();
                sink.FinishOperations(E_FAIL).unwrap();
            }
            let outcome = receipt.borrow_mut().outcome(Ok(()), false);
            assert!(outcome.completed);
            assert!(outcome.error.is_some());
            assert_eq!(fs::read(other).unwrap(), b"witness");
            assert_eq!(fs::read(path.with_extension("saved")).unwrap(), b"selected");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn native_predelete_refuses_a_same_content_replacement_without_deleting_anything() {
        std::thread::spawn(|| {
            let _apartment = Apartment::new().unwrap();
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("selected.txt");
            fs::write(&path, "same").unwrap();
            let proof = HistoryFileIdentity::from_file(&fs::File::open(&path).unwrap()).unwrap();
            let root = item(&path);
            let receipt = Rc::new(RefCell::new(Receipt::default()));
            let sink: IFileOperationProgressSink = DeleteSink {
                root: root.clone(),
                path: path.clone(),
                proof: Some(proof),
                receipt: receipt.clone(),
                folder: Default::default(),
                control: None,
            }
            .into();
            let saved = path.with_extension("saved");
            fs::rename(&path, &saved).unwrap();
            fs::write(&path, "same").unwrap();
            assert!(unsafe { sink.PreDeleteItem(0, &root) }.is_err());
            assert!(!receipt.borrow().preflight);
            assert!(!receipt.borrow().completed);
            assert_eq!(
                crate::models::error::SourceSelectionFailure::from_message(
                    receipt.borrow().error.as_deref().unwrap()
                ),
                Some(true)
            );
            assert_eq!(fs::read(path).unwrap(), b"same");
            assert_eq!(fs::read(saved).unwrap(), b"same");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn recycling_never_proceeds_without_the_shell_promise_to_recycle() {
        let promised = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
        // Flags observed on Windows 11: 0x282 on NTFS, 0x202 on a SUBST drive.
        assert!(!refuses_recycling(true, 0x282));
        assert!(refuses_recycling(true, 0x202));
        assert!(refuses_recycling(true, 0x282 & !promised));
        assert!(!refuses_recycling(false, 0x202));
    }

    #[test]
    fn a_recycle_without_recycle_bin_destination_is_a_destruction() {
        let completed = |recycle, payload: Option<PathBuf>| {
            let mut receipt = Receipt {
                recycle,
                preflight: true,
                payload,
                ..Default::default()
            };
            receipt.post(S_OK);
            receipt.outcome(Ok(()), false)
        };
        let destroyed = completed(true, None);
        assert!(destroyed.completed && destroyed.destroyed);
        let error = destroyed.error.unwrap();
        assert_eq!(
            crate::models::error::ShellDeleteFailure::cause(&error),
            Some(crate::models::error::ShellDeleteCause::NotRecyclable)
        );
        let recycled = completed(true, Some(PathBuf::from(r"C:\$Recycle.Bin\S-1\$RABC.txt")));
        assert!(recycled.completed && !recycled.destroyed && recycled.error.is_none());
        // A permanent delete has no destination by design.
        let deleted = completed(false, None);
        assert!(deleted.completed && !deleted.destroyed && deleted.error.is_none());
    }

    #[test]
    fn a_declined_destruction_keeps_the_item_and_names_the_cause() {
        let mut receipt = Receipt {
            recycle: true,
            preflight: true,
            ..Default::default()
        };
        receipt.post(COPYENGINE_S_USER_IGNORED);
        let outcome = receipt.outcome(Ok(()), false);
        assert!(!outcome.completed && !outcome.destroyed);
        assert_eq!(
            crate::models::error::ShellDeleteFailure::cause(&outcome.error.unwrap()),
            Some(crate::models::error::ShellDeleteCause::NotRecyclable)
        );
    }

    #[test]
    fn invalid_literals_fail_before_native_dispatch_and_flags_stop_on_error() {
        let outcome = run(Path::new(r"C:\unselected*"), true, None);
        assert!(!outcome.completed);
        assert!(outcome.error.unwrap().contains("literal"));
        let flags = flags(true);
        assert_ne!((flags & FOFX_EARLYFAILURE).0, 0);
        assert_ne!((flags & FOF_NOERRORUI).0, 0);
        assert_ne!((flags & FOF_NO_CONNECTED_ELEMENTS).0, 0);
        assert_ne!((flags & FOF_ALLOWUNDO).0, 0);
        assert_eq!((super::flags(false) & FOF_ALLOWUNDO).0, 0);
    }
}
