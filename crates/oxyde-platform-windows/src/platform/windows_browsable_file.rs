//! Files the Shell also shows as folders, such as ZIP archives. `explorer.exe` browses
//! those it is given, whatever their default application: the Shell opens them in it
//! instead, as a double click in Explorer does. Those Explorer opens by default stay
//! with `explorer.exe`, as the Shell may refuse them (cabinets: invalid parameter).
use super::windows_com::{ComApartment, TaskMemory};
use super::windows_shell_selection::shell_wide;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    SHParseDisplayName, ShellExecuteExW, ASSOCSTR_EXECUTABLE, SEE_MASK_IDLIST, SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `path` in its default application if it is such a file and that application is
/// not Explorer; None for any other item, and for a name the Shell cannot address.
pub(super) fn open(path: &str) -> Option<Result<(), String>> {
    let file = crate::utils::path_text::decode(path);
    if !file.is_file() || default_program(&file).is_some_and(|program| is_explorer(&program)) {
        return None;
    }
    super::windows_open_with::on_own_thread(|| {
        let _com = ComApartment::sta().map_err(|error| error.to_string())?;
        Ok(with_browsable(path, launch))
    })
    .unwrap_or_else(|error| Some(Err(error)))
}

/// The program opening `file` by default; None for a packaged application.
fn default_program(file: &Path) -> Option<String> {
    let extension = file.extension()?.to_string_lossy();
    super::windows_open_with::association(&format!(".{extension}"), ASSOCSTR_EXECUTABLE)
}

fn is_explorer(program: &str) -> bool {
    Path::new(program)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

/// Runs `work` on the Shell's identifier of the file `path`, if it is also a folder.
fn with_browsable<T>(path: &str, work: impl FnOnce(*mut ITEMIDLIST) -> T) -> Option<T> {
    let wide = shell_wide(path).ok()?;
    let mut item = std::ptr::null_mut();
    let mut attributes = 0;
    // SAFETY: a NUL-terminated path; the identifier returned is owned here.
    let _allocation = unsafe {
        SHParseDisplayName(
            PCWSTR(wide.as_ptr()),
            None,
            &mut item,
            SFGAO_FOLDER.0 as u32,
            Some(&mut attributes),
        )
        .ok()?;
        TaskMemory::new(item)
    };
    (attributes & SFGAO_FOLDER.0 as u32 != 0).then(|| work(item))
}

fn launch(item: *mut ITEMIDLIST) -> Result<(), String> {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // This thread ends right after the call.
        fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC,
        lpIDList: item.cast(),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the identifier outlives the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        // Windows asked which application to use, and got no answer.
        Err(error) if error.code() != ERROR_CANCELLED.to_hresult() => Err(error.message()),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "windows_browsable_file/tests/items.rs"]
mod items_tests;
