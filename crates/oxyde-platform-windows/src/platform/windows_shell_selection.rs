//! Build one Shell context menu for the complete selection, including search results.
use super::windows_com::TaskMemory;
use crate::models::CommandError;
use crate::utils::path_security::validate_path;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, Common::ITEMIDLIST, IContextMenu, ILCombine, IShellFolder, IShellItemArray,
    SHBindToObject, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
};
#[path = "windows_shell_selection/controls.rs"]
mod controls;
#[path = "windows_shell_selection/thread.rs"]
pub(super) mod thread;

/// The caller owns an initialized COM apartment for the lifetime of the returned menu.
pub(super) fn selection_context_menu(paths: &[String]) -> Result<IContextMenu, CommandError> {
    let selection = shell_selection(paths)?;
    unsafe {
        selection
            .BindToHandler(None, &BHID_SFUIObject)
            .map_err(|error| CommandError::SystemError(error.to_string()))
    }
}

/// The Shell parses Win32 paths, which drop trailing dots and spaces: for
/// `notes.` it would act on its twin `notes`. Such names are refused instead.
pub(super) fn shell_path(path: &str) -> Result<std::path::PathBuf, CommandError> {
    let unaddressable = std::path::Path::new(path).components().any(|component| {
        matches!(component, std::path::Component::Normal(name)
            if name.to_string_lossy().ends_with(['.', ' ']))
    });
    if unaddressable {
        return Err(CommandError::PathError(format!(
            "{}: {path}",
            crate::models::error::SHELL_NAME_UNADDRESSABLE
        )));
    }
    validate_path(path).map(|path| crate::utils::path_text::decoded(&path).into_owned())
}

/// `shell_path` for `SHParseDisplayName`: NUL-terminated, with backslashes. A name
/// with a lone surrogate keeps it.
pub(super) fn shell_wide(path: &str) -> Result<Vec<u16>, CommandError> {
    let wide = crate::utils::path_text::wide(shell_path(path)?)
        .map_err(|error| CommandError::PathError(error.to_string()))?;
    Ok(wide
        .into_iter()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .collect())
}

type IdList = TaskMemory<ITEMIDLIST>;

/// The Shell's absolute identifiers of `paths`, in their order. Items that follow one
/// another in a folder are looked up in it if they are files, rather than each from the desktop down.
pub(super) fn identifiers(paths: &[String]) -> Result<Vec<IdList>, CommandError> {
    let mut lists = Vec::with_capacity(paths.len());
    let mut previous: Option<PathBuf> = None;
    let mut folder: Option<Folder> = None;
    for path in paths {
        let parent = shell_path(path)?.parent().map(Path::to_path_buf);
        if parent.is_none() || parent != previous {
            folder = None;
        } else if folder.is_none() {
            folder = parent.as_deref().and_then(Folder::open);
        }
        let wide = shell_wide(path)?;
        let list = match folder.as_ref().and_then(|folder| folder.item(&wide)) {
            Some(list) => list,
            None => parse(&wide).map_err(|error| CommandError::SystemError(error.to_string()))?,
        };
        lists.push(list);
        previous = parent;
    }
    Ok(lists)
}

fn parse(path: &[u16]) -> windows::core::Result<IdList> {
    let mut list = std::ptr::null_mut();
    // SAFETY: a terminated path; the list is the caller's to free.
    unsafe {
        SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut list, 0, None)?;
        Ok(TaskMemory::new(list))
    }
}

struct Folder {
    list: IdList,
    folder: IShellFolder,
}

impl Folder {
    fn open(path: &Path) -> Option<Self> {
        let path = crate::utils::path_text::wide(path).ok()?;
        let list = parse(&path).ok()?;
        // SAFETY: the list lives through the call.
        let folder = unsafe { SHBindToObject(None, list.pointer(), None) }.ok()?;
        Some(Self { list, folder })
    }

    /// The absolute identifiers of the file at `path`, NUL-terminated, of this folder. None
    /// for a folder: the Shell names Documents and its like otherwise from the desktop.
    fn item(&self, path: &[u16]) -> Option<IdList> {
        let start = path.iter().rposition(|unit| *unit == u16::from(b'\\'))? + 1;
        let name = PCWSTR(path[start..].as_ptr());
        let mut child = std::ptr::null_mut();
        let mut attributes = SFGAO_FOLDER.0;
        // SAFETY: a terminated name; both lists are owned, the child until the end of this.
        unsafe {
            self.folder
                .ParseDisplayName(
                    HWND::default(),
                    None,
                    name,
                    None,
                    &mut child,
                    &mut attributes,
                )
                .ok()?;
            let child = TaskMemory::new(child);
            if attributes & SFGAO_FOLDER.0 != 0 {
                return None;
            }
            let list = ILCombine(Some(self.list.pointer()), Some(child.pointer()));
            (!list.is_null()).then(|| TaskMemory::new(list))
        }
    }
}

pub(super) fn shell_selection(paths: &[String]) -> Result<IShellItemArray, CommandError> {
    let lists = identifiers(paths)?;
    let pidls: Vec<_> = lists.iter().map(TaskMemory::pointer).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&pidls) }
        .map_err(|error| CommandError::SystemError(error.to_string()))
}

#[cfg(test)]
#[path = "windows_shell_selection/tests/selection.rs"]
mod selection_tests;

#[cfg(test)]
#[path = "windows_shell_selection/tests/native_dialog.rs"]
mod native_dialog_tests;

#[cfg(test)]
fn properties_data_object(
    paths: &[String],
) -> Result<windows::Win32::System::Com::IDataObject, CommandError> {
    properties_ui_object(paths)
}

fn properties_ui_object<T: windows::core::Interface>(paths: &[String]) -> Result<T, CommandError> {
    use windows::Win32::UI::Shell::{ILFindLastID, SHBindToParent, SHGetDesktopFolder};
    if paths.is_empty() {
        return Err(CommandError::SystemError("Empty Shell selection".into()));
    }
    unsafe {
        let mut parents = Vec::with_capacity(paths.len());
        for path in paths {
            let validated = shell_path(path)?;
            parents.push(validated.parent().map(|parent| {
                crate::utils::path_text::encode(parent)
                    .replace('/', "\\")
                    .to_lowercase()
            }));
        }
        let lists = identifiers(paths)?;
        let pidls: Vec<_> = lists.iter().map(TaskMemory::pointer).collect();
        // Ask the filesystem folder itself for sibling items. The array handler
        // may manufacture a Desktop identity that merged properties cannot resolve.
        if parents[0].is_some() && parents.iter().all(|parent| parent == &parents[0]) {
            let folder: IShellFolder = SHBindToParent(pidls[0], None)
                .map_err(|error| CommandError::SystemError(error.to_string()))?;
            let children: Vec<_> = pidls
                .iter()
                .map(|pidl| ILFindLastID(*pidl) as *const _)
                .collect();
            folder
                .GetUIObjectOf(HWND::default(), &children, None)
                .map_err(|error| CommandError::SystemError(error.to_string()))
        } else {
            let desktop = SHGetDesktopFolder()
                .map_err(|error| CommandError::SystemError(error.to_string()))?;
            desktop
                .GetUIObjectOf(HWND::default(), &pidls, None)
                .map_err(|error| CommandError::SystemError(error.to_string()))
        }
    }
}

/// Reports the opening through `opened`, then keeps this thread alive while the
/// sheet holds it, which a leaking property handler can make last until exit.
pub(super) fn show_properties(
    paths: &[String],
    opened: impl FnOnce(&Result<(), CommandError>),
) -> Result<(), CommandError> {
    use windows::core::{PCSTR, PSTR};
    use windows::Win32::UI::Shell::{CMINVOKECOMMANDINFO, GCS_VERBA, SEE_MASK_NOASYNC};
    use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL};
    if paths.is_empty() {
        return Err(CommandError::SystemError("Empty Shell selection".into()));
    }
    let _com = super::windows_com::ComApartment::sta()
        .map_err(|error| CommandError::SystemError(error.to_string()))?;
    let _controls = controls::Controls::new().map_err(CommandError::SystemError)?;
    let shell_thread = thread::ShellThread::new().map_err(CommandError::SystemError)?;
    let menu: IContextMenu = properties_ui_object(paths)?;
    unsafe {
        let popup =
            CreatePopupMenu().map_err(|error| CommandError::SystemError(error.to_string()))?;
        let queried = menu.QueryContextMenu(popup, 0, 1, 0x7fff, 0);
        let result = (|| {
            queried
                .ok()
                .map_err(|error| CommandError::SystemError(error.to_string()))?;
            let count = queried.0 as u32 & 0xffff;
            let offset = (0..count)
                .find(|offset| {
                    let mut buffer = [0u8; 128];
                    menu.GetCommandString(
                        *offset as usize,
                        GCS_VERBA,
                        None,
                        PSTR(buffer.as_mut_ptr()),
                        buffer.len() as u32,
                    )
                    .is_ok()
                        && std::ffi::CStr::from_bytes_until_nul(&buffer)
                            .is_ok_and(|verb| verb.to_bytes() == b"properties")
                })
                .ok_or_else(|| {
                    CommandError::SystemError("No properties command for the selection".into())
                })?;
            let info = CMINVOKECOMMANDINFO {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                fMask: SEE_MASK_NOASYNC,
                lpVerb: PCSTR(offset as usize as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            menu.InvokeCommand(&info)
                .map_err(|error| CommandError::SystemError(error.to_string()))
        })();
        let _ = DestroyMenu(popup);
        drop(menu);
        opened(&result);
        shell_thread.wait();
        result
    }
}
