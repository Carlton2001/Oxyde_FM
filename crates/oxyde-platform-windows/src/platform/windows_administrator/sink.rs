//! What Windows reports of the one change asked: anything else is refused before it happens.
use super::super::AdministratorError;
use super::errors;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use windows::core::{implement, Error, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_ABORT, S_OK};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    COPYENGINE_S_DONT_PROCESS_CHILDREN, SIGDN_FILESYSPATH,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    New,
    Copy,
    Rename,
    Remove,
}

#[derive(Default)]
pub(super) struct Receipt {
    awaited: Option<Change>,
    announced: bool,
    /// Why a removal was stopped before its effect.
    kept: Option<std::io::ErrorKind>,
    /// Nobody waits for the change any more: nothing begins.
    given_up: bool,
    /// When Windows last told of the change.
    heard: Option<Instant>,
    result: Option<HRESULT>,
    /// The name Windows gave, when it told.
    name: Option<OsString>,
}

pub(super) fn locked(receipt: &Mutex<Receipt>) -> MutexGuard<'_, Receipt> {
    receipt.lock().unwrap_or_else(|error| error.into_inner())
}

impl Receipt {
    /// Awaits `change`, and nothing else.
    pub(super) fn expect(&mut self, change: Change) -> Result<(), AdministratorError> {
        if self.given_up {
            return Err(AdministratorError::Lost("given up".into()));
        }
        *self = Self {
            awaited: Some(change),
            heard: Some(Instant::now()),
            ..Default::default()
        };
        Ok(())
    }

    pub(super) fn heard(&self) -> Option<Instant> {
        self.heard
    }

    pub(super) fn give_up(&mut self) {
        self.given_up = true;
    }

    fn announce(&mut self, change: Change) -> windows::core::Result<()> {
        self.heard = Some(Instant::now());
        if self.awaited == Some(change) && !self.announced && !self.given_up {
            self.announced = true;
            return Ok(());
        }
        if self.awaited == Some(Change::Remove) {
            self.kept
                .get_or_insert(std::io::ErrorKind::DirectoryNotEmpty);
        }
        Err(Error::from_hresult(E_ABORT))
    }

    /// Only a folder is removed: for good, a file or a link would lose more than its name.
    fn announce_removal(&mut self, folder: bool) -> windows::core::Result<()> {
        if !self.announced && !folder {
            self.kept = Some(std::io::ErrorKind::NotADirectory);
            return Err(Error::from_hresult(E_ABORT));
        }
        self.announce(Change::Remove)
    }

    fn finish(&mut self, change: Change, result: HRESULT, item: Ref<IShellItem>) {
        self.heard = Some(Instant::now());
        if self.awaited == Some(change) && self.result.is_none() {
            self.result = Some(result);
            self.name = item.as_ref().and_then(file_name);
        }
    }

    pub(super) fn outcome(
        &mut self,
        performed: windows::core::Result<()>,
    ) -> Result<Option<OsString>, AdministratorError> {
        if let Some(kind) = self.kept {
            return Err(std::io::Error::from(kind).into());
        }
        match self.result {
            // Only these two are receipts: a skipped item also succeeds.
            Some(S_OK | COPYENGINE_S_DONT_PROCESS_CHILDREN) => Ok(self.name.take()),
            Some(result) => Err(errors::failure(Error::from_hresult(result))),
            None => Err(match performed {
                Err(error) => errors::failure(error),
                Ok(()) => std::io::Error::other("Windows did not confirm the change").into(),
            }),
        }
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

/// A folder itself, no link to one. The caller holds its parents.
fn is_folder(item: &IShellItem) -> bool {
    use std::os::windows::fs::MetadataExt;
    path(item)
        .and_then(|path| std::fs::symlink_metadata(path).ok())
        .is_some_and(|metadata| {
            let attributes = metadata.file_attributes();
            attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
                && attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
        })
}

#[implement(IFileOperationProgressSink)]
pub(super) struct Sink(pub(super) Arc<Mutex<Receipt>>);

impl Sink_Impl {
    fn receipt(&self) -> MutexGuard<'_, Receipt> {
        locked(&self.0)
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
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        self.receipt().announce(Change::Rename)
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        result: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.receipt().finish(Change::Rename, result, item);
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Err(Error::from_hresult(E_ABORT))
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
        self.receipt().announce(Change::Copy)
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
        self.receipt().finish(Change::Copy, result, item);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        let folder = item.as_ref().is_some_and(is_folder);
        self.receipt().announce_removal(folder)
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        result: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.receipt()
            .finish(Change::Remove, result, Ref::default());
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        self.receipt().announce(Change::New)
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
        self.receipt().finish(Change::New, result, item);
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        self.receipt().heard = Some(Instant::now());
        Ok(())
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
