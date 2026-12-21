//! The menu of Oxyde's taskbar button: a task opening another main window, and the
//! favorite then pinned folders, each opened as a tab. The
//! list belongs to an application identity, the one the Setup gives its shortcuts: the
//! process takes it at start, so that the button and its menu are the same however
//! Oxyde was started. Entries are shortcuts to this program.
//!
//! Windows refuses an application's own categories when the user turned off recently
//! opened items in Start and jump lists; tasks are not concerned. The folders are
//! then listed as tasks.
use super::windows_com::ComApartment;
use super::TaskbarMenu;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSCoerceToCanonicalValue};
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
    SHGetStockIconInfo, SetCurrentProcessExplicitAppUserModelID, ShellLink, SHGSI_ICONLOCATION,
    SHSTOCKICONINFO, SIID_FOLDER,
};

/// The identity of the Setup's shortcuts (`AppUserModelID` in `oxyde.iss`); a debug
/// build keeps a button and a menu of its own.
pub(super) const IDENTITY: &str = if cfg!(debug_assertions) {
    "Oxyde.GPUI.Windows.Devel"
} else {
    "Oxyde.GPUI.Windows"
};
/// More folders than the menu shows are left out by the system; these are sent at most,
/// for each list.
const FOLDERS: usize = 20;
/// The title a shortcut shows in the menu.
const TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

/// The command line that opens `folder`. A root ends with a separator, which would
/// escape the closing quote: Oxyde reads `C:"` as the root it was.
fn arguments(folder: &str) -> String {
    format!("\"{folder}\"")
}

/// The folders to list: those with a path Oxyde can be started on, without the ones
/// the user removed from the menu, which the system refuses to list again.
fn listed<'a>(pinned: &'a [(String, String)], removed: &[String]) -> Vec<&'a (String, String)> {
    pinned
        .iter()
        .filter(|(_, path)| std::path::Path::new(path).is_absolute())
        .filter(|(_, path)| {
            !removed
                .iter()
                .any(|removed| removed.eq_ignore_ascii_case(&arguments(path)))
        })
        .take(FOLDERS)
        .collect()
}

struct Program(HSTRING);

/// What a shortcut of the menu shows.
enum Icon {
    Folder,
    Program,
}

impl Program {
    fn shortcut(
        &self,
        arguments: &str,
        title: &str,
        icon: Icon,
    ) -> windows::core::Result<IShellLinkW> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&self.0)?;
            link.SetArguments(&HSTRING::from(arguments))?;
            match icon {
                Icon::Folder => {
                    let mut stock = SHSTOCKICONINFO {
                        cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32,
                        ..Default::default()
                    };
                    if SHGetStockIconInfo(SIID_FOLDER, SHGSI_ICONLOCATION, &mut stock).is_ok() {
                        link.SetIconLocation(PCWSTR(stock.szPath.as_ptr()), stock.iIcon)?;
                    }
                }
                Icon::Program => link.SetIconLocation(&self.0, 0)?,
            }
            let mut value = PROPVARIANT::from(title);
            PSCoerceToCanonicalValue(&TITLE, &mut value)?;
            let properties: IPropertyStore = link.cast()?;
            properties.SetValue(&TITLE, &value)?;
            properties.Commit()?;
            Ok(link)
        }
    }
}

fn collection() -> windows::core::Result<IObjectCollection> {
    unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) }
}

/// The command lines of the shortcuts the user removed since the last list.
fn removed(shortcuts: &IObjectArray) -> Vec<String> {
    unsafe {
        (0..shortcuts.GetCount().unwrap_or(0))
            .filter_map(|index| {
                let link: IShellLinkW = shortcuts.GetAt(index).ok()?;
                let mut arguments = vec![0u16; 32768];
                link.GetArguments(&mut arguments).ok()?;
                let length = arguments
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(arguments.len());
                Some(String::from_utf16_lossy(&arguments[..length]))
            })
            .collect()
    }
}

/// Gives the process its identity. Before its first window, which takes it.
pub(super) fn identify() {
    if let Err(error) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(IDENTITY)) }
    {
        log::warn!("Cannot set the application identity: {error}");
    }
}

pub(super) fn set(menu: &TaskbarMenu) -> windows::core::Result<()> {
    write(menu, IDENTITY)
}

fn write(menu: &TaskbarMenu, identity: &str) -> windows::core::Result<()> {
    let _apartment = ComApartment::sta_or_existing()?;
    let program = std::env::current_exe().map_err(|error| {
        windows::core::Error::new(windows::Win32::Foundation::E_FAIL, error.to_string())
    })?;
    let program = Program(HSTRING::from(program.as_os_str()));
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(identity))?;
        let mut shown = 0u32;
        let removed = removed(&list.BeginList::<IObjectArray>(&mut shown)?);
        let shortcuts = |folders: &[(String, String)]| {
            listed(folders, &removed)
                .into_iter()
                .map(|(name, path)| program.shortcut(&arguments(path), name, Icon::Folder))
                .collect::<windows::core::Result<Vec<_>>>()
        };
        // Favorites first: the system trims the menu from its bottom.
        let categories = [
            (&menu.favorites_category, shortcuts(&menu.favorites)?),
            (&menu.pinned_category, shortcuts(&menu.pinned)?),
        ];
        let tasks = collection()?;
        // Started without a location, Oxyde opens another main window.
        tasks.AddObject(&program.shortcut("", &menu.new_window, Icon::Program)?)?;
        let mut as_tasks = false;
        for (title, folders) in categories.iter().filter(|(_, folders)| !folders.is_empty()) {
            if !as_tasks {
                let category = collection()?;
                for folder in folders {
                    category.AddObject(folder)?;
                }
                match list.AppendCategory(
                    &HSTRING::from(title.as_str()),
                    &category.cast::<IObjectArray>()?,
                ) {
                    Ok(()) => continue,
                    Err(error) => {
                        // Recently opened items are turned off: only tasks are listed.
                        log::info!("Folders listed as taskbar tasks: {error}");
                        as_tasks = true;
                    }
                }
            }
            // No line under them: Windows 11 draws it from edge to edge, unlike its
            // own, and the folder icons set them apart from the task already.
            for folder in folders {
                tasks.AddObject(folder)?;
            }
        }
        list.AddUserTasks(&tasks.cast::<IObjectArray>()?)?;
        list.CommitList()
    }
}

#[cfg(test)]
#[path = "windows_jump_list/tests/folders.rs"]
mod tests;
