use windows::Win32::Foundation::{GetLastError, SetLastError, HWND, WIN32_ERROR};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, GWLP_HWNDPARENT, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE,
};

pub(super) fn set_owner(window: HWND, owner: HWND) -> Result<(), String> {
    if window == owner || window.0.is_null() || owner.0.is_null() {
        return Err("Invalid tool window owner".into());
    }
    unsafe {
        // These are top-level windows: GWLP_HWNDPARENT sets ownership, not
        // WS_CHILD parenting. The owner remains enabled and other apps can
        // cover both windows; no global topmost flag is used.
        SetLastError(WIN32_ERROR(0));
        let previous = SetWindowLongPtrW(window, GWLP_HWNDPARENT, owner.0 as isize);
        let error = GetLastError();
        if previous == 0 && error.0 != 0 {
            return Err(std::io::Error::from_raw_os_error(error.0 as i32).to_string());
        }
    }
    Ok(())
}

/// Puts `window` in front of the other windows, its owned ones with it, leaving the
/// active window and its pointer capture as they are.
pub(super) fn raise(window: HWND) -> Result<(), String> {
    unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
    .map_err(|error| error.to_string())
}

/// Gives the foreground to `owner` while this process has it. A window closing hands
/// it to its owner only when the owner is enabled: an application's window stays
/// disabled under Oxyde's file chooser until the answer reaches it, so the chooser
/// would leave the foreground to another application.
pub(super) fn return_foreground(owner: HWND) {
    unsafe {
        if owner.0.is_null() || !IsWindow(Some(owner)).as_bool() {
            return;
        }
        let mut process = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        if process == GetCurrentProcessId() {
            let _ = SetForegroundWindow(owner);
        }
    }
}

#[cfg(test)]
#[path = "windows_window_owner/tests/ownership.rs"]
mod tests;
