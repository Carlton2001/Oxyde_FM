//! What Windows reports of the changes asked, one after the other: anything else is refused
//! before it happens.
use super::super::{AdministratorError, BatchControl, BatchOutcome, FileIdentity};
use super::errors;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use windows::core::{implement, Error, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, S_OK};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    COPYENGINE_S_DONT_PROCESS_CHILDREN, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    New,
    Copy,
    Rename,
    Remove,
    Recycle,
    /// Out of the Recycle Bin.
    Restore,
}

/// One change of a batch, known again when Windows announces it.
pub(super) enum Awaited {
    /// Gives this name; `size` bytes are copied.
    Named { name: OsString, size: u64 },
    /// Removes a folder, which holds nothing.
    EmptyFolder,
    /// Removes this very file, or link.
    File(FileIdentity),
    /// Recycles this very item, a folder with all it holds.
    Item(FileIdentity),
}

struct Item {
    awaited: Awaited,
    announced: bool,
    /// Why it was stopped before its effect.
    kept: Option<ErrorKind>,
    result: Option<HRESULT>,
    /// The name Windows gave, when it told; for the Recycle Bin, the whole path.
    name: Option<OsString>,
}

impl Item {
    fn size(&self) -> u64 {
        match self.awaited {
            Awaited::Named { size, .. } => size,
            _ => 0,
        }
    }

    fn done(&self) -> bool {
        // Only these two are receipts: a skipped item also succeeds.
        matches!(self.result, Some(S_OK | COPYENGINE_S_DONT_PROCESS_CHILDREN))
            && self.kept.is_none()
    }
}

#[derive(Default)]
pub(super) struct Receipt {
    change: Option<Change>,
    items: Vec<Item>,
    /// How many of them Windows announced.
    begun: usize,
    control: Option<Arc<BatchControl>>,
    /// Nobody waits for the changes any more: nothing begins, and a file under way stops.
    given_up: bool,
    /// When Windows last told of them.
    heard: Option<Instant>,
}

pub(super) fn locked(receipt: &Mutex<Receipt>) -> MutexGuard<'_, Receipt> {
    receipt.lock().unwrap_or_else(|error| error.into_inner())
}

impl Receipt {
    /// Awaits these changes in this order, and nothing else.
    pub(super) fn expect(
        &mut self,
        change: Change,
        items: Vec<Awaited>,
        control: Option<Arc<BatchControl>>,
    ) -> Result<(), AdministratorError> {
        if self.given_up {
            return Err(AdministratorError::Lost("given up".into()));
        }
        let items = items.into_iter().map(|awaited| Item {
            awaited,
            announced: false,
            kept: None,
            result: None,
            name: None,
        });
        *self = Self {
            change: Some(change),
            items: items.collect(),
            control,
            heard: Some(Instant::now()),
            ..Default::default()
        };
        Ok(())
    }

    /// Awaits nothing, so that no answer about the changes before is taken for another.
    pub(super) fn forget(&mut self) {
        self.change = None;
        self.items.clear();
        self.begun = 0;
    }

    /// Leaves out the changes from `length` on, which could not be asked.
    pub(super) fn shorten(&mut self, length: usize) {
        self.items.truncate(length);
    }

    /// Which kind of deletion is asked: Windows announces both alike.
    fn deletion(&self) -> Change {
        match self.change {
            Some(Change::Recycle) => Change::Recycle,
            _ => Change::Remove,
        }
    }

    pub(super) fn heard(&self) -> Option<Instant> {
        self.heard
    }

    pub(super) fn give_up(&mut self) {
        self.given_up = true;
    }

    /// Accepts the next change if `known` recognizes it.
    fn announce(
        &mut self,
        change: Change,
        known: impl FnOnce(&Awaited) -> Result<(), Option<ErrorKind>>,
    ) -> windows::core::Result<()> {
        self.heard = Some(Instant::now());
        let refused = || Err(Error::from_hresult(E_ABORT));
        if self.change != Some(change) || self.given_up {
            return refused();
        }
        let begun = self.begun;
        let Some(item) = self.items.get_mut(begun) else {
            // Beyond the changes asked, only what a folder holds is ever met: one to remove is
            // not empty, and one to recycle cannot go whole.
            let kept = match change {
                Change::Remove => ErrorKind::DirectoryNotEmpty,
                _ => ErrorKind::ResourceBusy,
            };
            let deletion = matches!(change, Change::Remove | Change::Recycle);
            if let Some(last) = self.items.last_mut().filter(|_| deletion) {
                last.kept.get_or_insert(kept);
            }
            return refused();
        };
        if let Err(kept) = known(&item.awaited) {
            item.kept = kept;
            return refused();
        }
        item.announced = true;
        self.begun += 1;
        Ok(())
    }

    fn finish(&mut self, change: Change, result: HRESULT, name: Option<OsString>) {
        self.heard = Some(Instant::now());
        if self.change != Some(change) {
            return;
        }
        let Some(item) = self.items[..self.begun].last_mut() else {
            return;
        };
        if item.result.is_none() {
            item.result = Some(result);
            item.name = name;
            self.count(0);
        }
    }

    /// `current` bytes of the change under way are written, and all of those done.
    fn count(&self, current: u64) {
        if let Some(control) = &self.control {
            let done: u64 = self
                .items
                .iter()
                .filter(|item| item.done())
                .map(Item::size)
                .sum();
            control.bytes.store(done + current, Ordering::Relaxed);
        }
    }

    /// `done` parts of `total` of the whole batch. Stopped here, Windows removes the file cut
    /// short, but the operation serves no more: small files end first.
    fn progress(&mut self, total: u32, done: u32, cancelled: bool) -> windows::core::Result<()> {
        self.heard = Some(Instant::now());
        if self.given_up {
            return Err(Error::from_hresult(E_ABORT));
        }
        let [item] = self.items.as_slice() else {
            return Ok(());
        };
        if item.result.is_none() {
            let share = u64::from(done.min(total)) as u128 * u128::from(item.size());
            self.count((share / u128::from(total.max(1))) as u64);
            if cancelled {
                return Err(Error::from_hresult(E_ABORT));
            }
        }
        Ok(())
    }

    /// What became of each change, `performed` being the answer to them all, or None when
    /// it did not come.
    pub(super) fn outcomes(
        &mut self,
        performed: Option<windows::core::Result<()>>,
        path: &dyn Fn(usize, Option<OsString>) -> Result<PathBuf, AdministratorError>,
    ) -> Vec<BatchOutcome> {
        let lost = || AdministratorError::Lost("no answer".into());
        let cancelled = self.control.as_ref().is_some_and(|it| it.cancelled());
        // Windows may answer that all went well with nothing done.
        let mut unexplained = Some(match performed {
            None => lost(),
            Some(Err(error)) => errors::failure(error),
            Some(Ok(())) => std::io::Error::other("Windows did not confirm the change").into(),
        })
        .filter(|error| !cancelled || matches!(error, AdministratorError::Lost(_)));
        let mut outcomes = Vec::with_capacity(self.items.len());
        for (index, item) in self.items.iter_mut().enumerate() {
            outcomes.push(if item.done() {
                path(index, item.name.take()).map_or_else(BatchOutcome::Failed, BatchOutcome::Done)
            } else if let Some(kind) = item.kept {
                unexplained = None;
                BatchOutcome::Failed(match kind {
                    ErrorKind::Unsupported => super::not_recyclable(
                        "Windows would delete the item permanently instead of recycling it",
                    ),
                    kind => std::io::Error::from(kind).into(),
                })
            } else if let Some(result) = item.result {
                unexplained = None;
                BatchOutcome::Failed(errors::failure(Error::from_hresult(result)))
            } else if let Some(error) = unexplained.take() {
                BatchOutcome::Failed(error)
            } else {
                BatchOutcome::NotReached
            });
        }
        outcomes
    }
}

fn path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the string belongs to this call, which frees it.
    unsafe {
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        super::super::windows_com::take_string(path)
            .ok()
            .map(PathBuf::from)
    }
}

fn file_name(item: &IShellItem) -> Option<OsString> {
    path(item)?.file_name().map(Into::into)
}

/// Whether `path` is what was to be removed: for good, anything else would be a loss. The
/// caller holds its parents.
fn removable(awaited: &Awaited, path: Option<&Path>) -> Result<(), Option<ErrorKind>> {
    use std::os::windows::fs::MetadataExt;
    let found = path
        .and_then(|path| super::super::windows_administrator::entry(path).ok())
        .ok_or(Some(ErrorKind::NotFound))?;
    let metadata = found.metadata().map_err(|error| Some(error.kind()))?;
    let is = |attribute: FILE_FLAGS_AND_ATTRIBUTES| metadata.file_attributes() & attribute.0 != 0;
    let folder = is(FILE_ATTRIBUTE_DIRECTORY);
    let same = |expected: &FileIdentity| {
        let found = super::super::platform().file_identity(&found);
        if found.is_ok_and(|found| found == *expected) {
            Ok(())
        } else {
            Err(Some(ErrorKind::InvalidData))
        }
    };
    match awaited {
        // Itself, no link to one.
        Awaited::EmptyFolder if folder && !is(FILE_ATTRIBUTE_REPARSE_POINT) => Ok(()),
        Awaited::EmptyFolder => Err(Some(ErrorKind::NotADirectory)),
        // A link to a folder is no folder.
        Awaited::File(_) if metadata.is_dir() => Err(Some(ErrorKind::InvalidData)),
        Awaited::File(expected) | Awaited::Item(expected) => same(expected),
        Awaited::Named { .. } => Err(None),
    }
}

fn named(awaited: &Awaited, given: &PCWSTR) -> Result<(), Option<ErrorKind>> {
    use std::os::windows::ffi::OsStringExt;
    if given.is_null() {
        return Ok(());
    }
    // SAFETY: Windows passes a string that lives for the call.
    let given = OsString::from_wide(unsafe { given.as_wide() });
    match awaited {
        Awaited::Named { name, .. } if given.is_empty() || *name == given => Ok(()),
        _ => Err(None),
    }
}

#[implement(IFileOperationProgressSink)]
pub(super) struct Sink(pub(super) Arc<Mutex<Receipt>>);

impl Sink_Impl {
    fn receipt(&self) -> MutexGuard<'_, Receipt> {
        locked(&self.0)
    }

    /// Waits out a pause, telling meanwhile that Windows is not at fault. False once cancelled.
    fn proceeds(&self) -> bool {
        let Some(control) = self.receipt().control.clone() else {
            return true;
        };
        control.proceeds(&mut || self.receipt().heard = Some(Instant::now()))
    }

    fn begins(
        &self,
        change: Change,
        known: impl FnOnce(&Awaited) -> Result<(), Option<ErrorKind>>,
    ) -> windows::core::Result<()> {
        if !self.proceeds() {
            return Err(Error::from_hresult(E_ABORT));
        }
        self.receipt().announce(change, known)
    }
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        name: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.begins(Change::Rename, |awaited| named(awaited, name))
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let name = item.as_ref().and_then(file_name);
        self.receipt().finish(Change::Rename, result, name);
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        name: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.begins(Change::Restore, |awaited| named(awaited, name))
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let name = item.as_ref().and_then(file_name);
        self.receipt().finish(Change::Restore, result, name);
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        name: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.begins(Change::Copy, |awaited| named(awaited, name))
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let name = item.as_ref().and_then(file_name);
        self.receipt().finish(Change::Copy, result, name);
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        let path = item.as_ref().and_then(path);
        let change = self.receipt().deletion();
        // Told before the effect: Windows would destroy it instead.
        let recycled = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        self.begins(change, |awaited| {
            if change == Change::Recycle && !recycled {
                return Err(Some(ErrorKind::Unsupported));
            }
            removable(awaited, path.as_deref())
        })
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        result: HRESULT,
        recycled: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let change = self.receipt().deletion();
        let place = recycled.as_ref().filter(|_| change == Change::Recycle);
        let place = place.and_then(path).map(Into::into);
        self.receipt().finish(change, result, place);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, name: &PCWSTR) -> windows::core::Result<()> {
        self.begins(Change::New, |awaited| named(awaited, name))
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        result: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        let name = item.as_ref().and_then(file_name);
        self.receipt().finish(Change::New, result, name);
        Ok(())
    }
    fn UpdateProgress(&self, total: u32, done: u32) -> windows::core::Result<()> {
        let cancelled = !self.proceeds();
        self.receipt().progress(total, done, cancelled)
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
