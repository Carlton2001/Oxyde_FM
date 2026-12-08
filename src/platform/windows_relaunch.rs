//! What the taskbar starts from a main window's button, on a middle click or Shift+click,
//! and what it pins: this program with no argument, which opens another window. Windows
//! otherwise looks for a shortcut carrying the process identity, which only the Setup
//! creates: a debug or portable copy would get a button starting nothing, and a portable
//! copy beside an installed one would start the installed one.
//!
//! The properties are removed when the window is destroyed, as Windows asks.
use super::windows_com::ComApartment;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, PROPERTYKEY, WPARAM};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, PSCoerceToCanonicalValue, SHGetPropertyStoreForWindow,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::WM_DESTROY;

const SUBCLASS: usize = 0x4f58524c;
/// The format of the `System.AppUserModel` properties.
const FORMAT: windows::core::GUID =
    windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
const RELAUNCH_COMMAND: PROPERTYKEY = PROPERTYKEY {
    fmtid: FORMAT,
    pid: 2,
};
const RELAUNCH_ICON: PROPERTYKEY = PROPERTYKEY {
    fmtid: FORMAT,
    pid: 3,
};
const RELAUNCH_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: FORMAT,
    pid: 4,
};
const IDENTITY: PROPERTYKEY = PROPERTYKEY {
    fmtid: FORMAT,
    pid: 5,
};
/// The name the Setup gives its shortcuts.
const NAME: &str = "Oxyde";

pub(super) fn set(window: HWND, identity: &str) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let program = program.to_string_lossy();
    let _apartment = ComApartment::sta_or_existing().map_err(|error| error.to_string())?;
    let values = [
        (IDENTITY, identity.to_string()),
        (RELAUNCH_COMMAND, format!("\"{program}\"")),
        (RELAUNCH_ICON, format!("{program},0")),
        (RELAUNCH_NAME, NAME.to_string()),
    ];
    unsafe {
        let store: IPropertyStore =
            SHGetPropertyStoreForWindow(window).map_err(|error| error.to_string())?;
        for (key, value) in values {
            let mut value = PROPVARIANT::from(value.as_str());
            PSCoerceToCanonicalValue(&key, &mut value).map_err(|error| error.to_string())?;
            store
                .SetValue(&key, &value)
                .map_err(|error| error.to_string())?;
        }
        store.Commit().map_err(|error| error.to_string())?;
        if !SetWindowSubclass(window, Some(subclass), SUBCLASS, 0).as_bool() {
            clear(window);
            return Err("Cannot follow the window's destruction".into());
        }
    }
    Ok(())
}

fn clear(window: HWND) {
    let Ok(_apartment) = ComApartment::sta_or_existing() else {
        return;
    };
    unsafe {
        let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(window) else {
            return;
        };
        for key in [RELAUNCH_COMMAND, RELAUNCH_ICON, RELAUNCH_NAME, IDENTITY] {
            let _ = store.SetValue(&key, &PROPVARIANT::default());
        }
        let _ = store.Commit();
    }
}

unsafe extern "system" fn subclass(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == WM_DESTROY {
        clear(window);
        let _ = unsafe { RemoveWindowSubclass(window, Some(subclass), id) };
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
