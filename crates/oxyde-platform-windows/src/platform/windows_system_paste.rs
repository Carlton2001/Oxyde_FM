//! Fallback paste through the shell's own Paste verb, for files Oxyde cannot copy:
//! virtual files (`FileGroupDescriptorW`) and paths a source has not written yet.
//! VMware Tools stages host folders only when the shell pastes them.
use log::warn;
use std::time::{Duration, Instant};
use windows::{
    core::{w, PCSTR, PCWSTR},
    Win32::{
        Foundation::WAIT_FAILED,
        System::{
            DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW},
            Ole::{OleInitialize, OleUninitialize, CF_HDROP},
        },
        UI::{
            Shell::{
                BHID_SFUIObject, IContextMenu, IShellItem, SHCreateItemFromParsingName,
                CMINVOKECOMMANDINFO,
            },
            WindowsAndMessaging::{
                DispatchMessageW, FindWindowExW, GetWindowThreadProcessId,
                MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
                MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SW_SHOWNORMAL,
            },
        },
    },
};

/// The shell may finish its transfer on this thread's messages after the verb returns.
const PUMP_AFTER_PASTE: Duration = Duration::from_secs(30);
/// While the shell's progress window of this process is open, the transfer goes on.
const PUMP_WHILE_TRANSFERRING: Duration = Duration::from_secs(12 * 3600);

/// How often the progress window is looked for.
const LOOK_EVERY: Duration = Duration::from_millis(20);

fn transferring() -> bool {
    own_window(w!("OperationStatusWindow"))
}

/// Whether this process has a window of `class`, behind another program's or not.
fn own_window(class: PCWSTR) -> bool {
    let mut previous = None;
    // Bounded: windows may change places meanwhile.
    for _ in 0..1000 {
        let Ok(window) = (unsafe { FindWindowExW(None, previous, class, None) }) else {
            return false;
        };
        let mut process = 0u32;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        if process == std::process::id() {
            return true;
        }
        previous = Some(window);
    }
    false
}

fn virtual_files_offered() -> bool {
    let format = unsafe { RegisterClipboardFormatW(windows::core::w!("FileGroupDescriptorW")) };
    format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Whether the clipboard offers only files the shell can paste.
pub(super) fn available() -> bool {
    virtual_files_offered()
}

fn invoke_paste(target: &str) -> windows::core::Result<()> {
    let target = crate::utils::path_text::hstring(target).map_err(|error| {
        windows::core::Error::new(windows::Win32::Foundation::E_INVALIDARG, error.to_string())
    })?;
    let folder: IShellItem = unsafe { SHCreateItemFromParsingName(&target, None) }?;
    let menu: IContextMenu = unsafe { folder.BindToHandler(None, &BHID_SFUIObject) }?;
    let info = CMINVOKECOMMANDINFO {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
        lpVerb: PCSTR(c"paste".as_ptr().cast()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { menu.InvokeCommand(&info) }
}

fn pump_messages(duration: Duration) {
    let started = Instant::now();
    while started.elapsed() < duration
        || (started.elapsed() < PUMP_WHILE_TRANSFERRING && transferring())
    {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        // The shell's copy thread reaches objects of this one through its messages: each
        // is served at once.
        let waited = unsafe {
            MsgWaitForMultipleObjectsEx(
                None,
                LOOK_EVERY.as_millis() as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if waited == WAIT_FAILED {
            std::thread::sleep(LOOK_EVERY);
        }
    }
}

/// Whether the shell has files to paste into `target`. It does not know Oxyde's paths of
/// a phone.
fn has_work(target: &str, files_offered: bool) -> Result<bool, String> {
    if files_offered && super::windows_portable::is_path(target) {
        return Err(crate::models::error::PASTE_UNREADABLE_FOR_PHONE.into());
    }
    Ok(files_offered)
}

/// Runs the shell's Paste into `target` on a dedicated OLE thread. Returns false when
/// the clipboard offers no files at all.
pub(super) fn paste_into(target: &str) -> Result<bool, String> {
    let hdrop = unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok();
    if !has_work(target, hdrop || virtual_files_offered())? {
        return Ok(false);
    }
    let target = target.to_owned();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("system-paste".into())
        .spawn(move || {
            if let Err(error) = unsafe { OleInitialize(None) } {
                let _ = sender.send(Err(format!("Cannot initialize OLE: {error}")));
                return;
            }
            let result = invoke_paste(&target);
            let succeeded = result.is_ok();
            let _ = sender.send(result.map_err(|error| error.to_string()));
            if succeeded {
                pump_messages(PUMP_AFTER_PASTE);
            }
            unsafe { OleUninitialize() };
        })
        .map_err(|error| error.to_string())?;
    let result = receiver
        .recv()
        .map_err(|_| "System paste stopped unexpectedly".to_string())?;
    if let Err(error) = &result {
        warn!("System paste failed: {error}");
    }
    result.map(|()| true)
}

#[cfg(test)]
#[path = "windows_system_paste/tests/windows.rs"]
mod tests;
