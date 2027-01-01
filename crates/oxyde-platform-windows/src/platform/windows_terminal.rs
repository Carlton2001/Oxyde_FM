//! Opens a folder in Windows Terminal with the command of its "Open in Terminal" entry in
//! File Explorer's menu: the `OpenTerminalHere` Explorer command of its package. Oxyde's own
//! menus offer it, so More options leaves that entry out (`windows_shell/menu_read.rs`).
use super::windows_registry;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{
    IExplorerCommand, IShellItem, IShellItemArray, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromShellItem,
};

/// The class of `OpenTerminalHere` in each Windows Terminal build, the release first, then
/// Preview, Canary and a development build (`src/cascadia/ShellExtension/OpenTerminalHere.h`).
/// The Shell's menu gives it as the entry's verb, in braces.
const OPEN_TERMINAL_HERE: [&str; 4] = [
    "9F156763-7844-4DC4-B2B1-901F640F5155",
    "02DB545A-3E20-46DE-83A5-1329B1E88B6B",
    "6119575F-6918-4392-AF16-C2C627AF9416",
    "52065414-E077-47EC-A3AC-1CC5455E1B54",
];

/// Packages registered for the current user.
const USER_PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

/// Whether `verb`, a canonical verb of the Shell's menu, is Windows Terminal's entry.
pub(super) fn is_open_terminal_verb(verb: &str) -> bool {
    verb.strip_prefix('{')
        .and_then(|verb| verb.strip_suffix('}'))
        .is_some_and(|class| {
            OPEN_TERMINAL_HERE
                .iter()
                .any(|known| known.eq_ignore_ascii_case(class))
        })
}

/// The first of those classes that a package registered for this user provides. Packaged
/// classes are listed for the machine, with the full name of each package providing them.
fn installed() -> Option<GUID> {
    let packages = windows_registry::open(HKEY_CURRENT_USER, USER_PACKAGES)?;
    OPEN_TERMINAL_HERE.iter().find_map(|class| {
        let index = windows_registry::open(
            HKEY_CLASSES_ROOT,
            &format!(r"PackagedCom\ClassIndex\{{{class}}}"),
        )?;
        windows_registry::subkey_names(index.0)
            .iter()
            .any(|package| windows_registry::open(packages.0, package).is_some())
            .then(|| GUID::try_from(*class).ok())
            .flatten()
    })
}

/// How long an answer serves: the actions bar asks at each frame that draws it, and a
/// Terminal installed or removed meanwhile is seen a moment later.
const ANSWER_KEPT: Duration = Duration::from_secs(2);

pub(super) fn offers() -> bool {
    static ANSWER: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut answer = ANSWER.lock().unwrap_or_else(PoisonError::into_inner);
    match *answer {
        Some((read, offered)) if read.elapsed() < ANSWER_KEPT => offered,
        _ => {
            let offered = installed().is_some();
            *answer = Some((Instant::now(), offered));
            offered
        }
    }
}

/// Runs the command on `path` as File Explorer does for the folder's entry.
pub(super) fn open(path: &str) -> Result<(), String> {
    let class = installed().ok_or("Windows Terminal is not installed")?;
    let wide =
        super::windows_shell_selection::shell_wide(path).map_err(|error| error.to_string())?;
    let _apartment = super::windows_com::ComApartment::sta().map_err(|error| error.to_string())?;
    // SAFETY: `wide` is NUL-terminated and outlives the call; the interfaces are released
    // before the apartment.
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(windows::core::PCWSTR(wide.as_ptr()), None)
                .map_err(|error| format!("{path}: {error}"))?;
        let items: IShellItemArray =
            SHCreateShellItemArrayFromShellItem(&item).map_err(|error| error.to_string())?;
        let command: IExplorerCommand = CoCreateInstance(&class, None, CLSCTX_ALL)
            .map_err(|error| format!("Windows Terminal: {error}"))?;
        command
            .Invoke(&items, None)
            .map_err(|error| format!("Windows Terminal: {error}"))
    }
}

#[cfg(test)]
mod tests;
