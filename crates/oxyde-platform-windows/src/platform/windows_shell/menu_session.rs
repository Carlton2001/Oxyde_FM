//! "More options": the Windows menu of a selection or of a folder's empty space, read on a
//! menu thread (`menu_thread.rs`) and kept there until one of its commands runs.
//!
//! The menu opening in Oxyde asks for a prefetch, so the Windows menu is usually read by the
//! time "More options" is reached; that request then takes the menu just read. Submenus an
//! extension fills late come empty with a number (`WinMenuItem::lazy`), fill while nothing is
//! asked, and are read when they open if they are not in yet. A command runs on the menu it
//! was read from, with the directory File Explorer gives it.

use super::menu_read::{self, Lazy, Options, Reader};
use super::menu_thread;
use super::{context_menu_for, query_menu, sharing, PopupMenuGuard};
use crate::models::{CommandError, NativeMenu, WinMenuItem};
use std::cell::RefCell;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::UI::Shell::{
    IContextMenu, CMF_CANRENAME, CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// A request for items read this recently takes that read: the prefetch made as the menu
/// opened.
const REUSE_FOR: Duration = Duration::from_secs(30);
/// A prefetch for items read this recently reads nothing: the rows pinned in Oxyde's menu
/// bear the number of that read, which another one would end. Longer than `REUSE_FOR`, as
/// the prefetch comes once they are shown.
const PREFETCH_AGAIN_AFTER: Duration = Duration::from_secs(32);
/// The context menu shows before its prefetch starts.
const PREFETCH_DELAY: Duration = Duration::from_millis(100);
/// A larger selection is read only when asked for.
const PREFETCH_MAX_ITEMS: usize = 64;
/// Once the menus showing it have closed, a menu is let go after this, which leaves a command
/// picked as they closed the time to reach it. Extensions may hold its items until then.
const CLOSED_FOR: Duration = Duration::from_secs(2);
/// A menu nothing asked for in this long is let go even if Oxyde's menus still show it; a
/// command picked later reads it again.
const KEEP_FOR: Duration = Duration::from_secs(300);
/// Rounds of 30 ms while a submenu fills; fewer while it has no entry at all.
const FILL_ROUNDS: u32 = 50;
const EMPTY_ROUNDS: u32 = 10;
/// Labels of slow submenus remembered, left to fill after their menu is in.
const SLOW_LABELS: usize = 32;
const FLAGS: u32 = CMF_NORMAL | CMF_EXPLORE | CMF_CANRENAME;
const CMIC_MASK_UNICODE: u32 = 0x4000;
const DRIVE_FIXED: u32 = 3;

#[derive(Clone, PartialEq, Eq)]
struct Key {
    paths: Vec<String>,
    background: bool,
}

struct LateSubmenu {
    at: Lazy,
    items: Option<Vec<WinMenuItem>>,
    /// Asked to fill once while nothing else was asked.
    tried: bool,
}

/// A menu waiting for a command. Its popup goes before the extensions' menu object.
struct Session {
    id: u64,
    key: Key,
    _popup: PopupMenuGuard,
    menu: IContextMenu,
    /// The folder of the items, or the folder itself for its empty space, NUL-terminated.
    /// Commands registered for a folder's background need it.
    directory: Vec<u16>,
    items: Vec<WinMenuItem>,
    late: Vec<LateSubmenu>,
    read_at: Instant,
    used_at: Instant,
    /// When the menus showing it closed, unless a request came since.
    closed_at: Option<Instant>,
}

enum Fill {
    Settled,
    GaveUp,
    /// Gave way to a job.
    Interrupted,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// The menu the owner window's messages go to: apart from `SESSION`, so that none is
    /// borrowed while an extension handles one.
    static MENU: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
/// The menu held, as read: the interface takes it without asking the menu thread.
static READY: Mutex<Option<Ready>> = Mutex::new(None);

struct Ready {
    key: Key,
    read_at: Instant,
    menu: NativeMenu,
}
static SLOW: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn expired() -> CommandError {
    CommandError::SystemError("This Windows menu is no longer open".into())
}

pub(in crate::platform) fn read(
    paths: &[String],
    background: bool,
) -> Result<NativeMenu, CommandError> {
    let key = Key {
        paths: paths.to_vec(),
        background,
    };
    menu_thread::call(move || read_here(key, REUSE_FOR))?
}

/// The menu of these items if it was read just now, without waiting.
pub(in crate::platform) fn ready(paths: &[String], background: bool) -> Option<NativeMenu> {
    lock(&READY)
        .as_ref()
        .filter(|ready| {
            ready.key.background == background
                && ready.key.paths == paths
                && ready.read_at.elapsed() < REUSE_FOR
        })
        .map(|ready| ready.menu.clone())
}

/// Reads and waits, except for what a prefetch leaves out: `None`.
pub(in crate::platform) fn read_early(
    paths: &[String],
    background: bool,
) -> Result<Option<NativeMenu>, CommandError> {
    if paths.is_empty() || paths.len() > PREFETCH_MAX_ITEMS {
        return Ok(None);
    }
    let key = Key {
        paths: paths.to_vec(),
        background,
    };
    menu_thread::call(move || {
        worth_prefetching(&key)
            .then(|| read_here(key, REUSE_FOR))
            .transpose()
    })?
}

/// Loads the extensions of files and folders with a read of two that every Windows has, for
/// the first menu asked for not to wait for them. Gives way to any request.
pub(in crate::platform) fn warm_up() {
    let Some(windows) = std::env::var_os("SystemRoot").map(std::path::PathBuf::from) else {
        return;
    };
    let samples = [windows.join("win.ini"), windows].map(|path| Key {
        paths: vec![path.to_string_lossy().into_owned()],
        background: false,
    });
    menu_thread::prefetch(
        move || {
            for key in samples {
                if menu_thread::job_waiting() {
                    break;
                }
                if let Err(error) = open(key, false) {
                    log::debug!("Windows menu warm-up failed: {error}");
                }
                MENU.with(|menu| menu.borrow_mut().take());
            }
        },
        Duration::ZERO,
    );
}

/// Does not wait: the menu thread reads the menu once the context menu has shown, unless a
/// request comes first. `pressed`: the button that will open the context menu has just gone
/// down, which leaves the time of a click to read it; it is let go soon if none opens.
pub(in crate::platform) fn prefetch(paths: &[String], background: bool, pressed: bool) {
    if paths.is_empty() || paths.len() > PREFETCH_MAX_ITEMS {
        return;
    }
    let key = Key {
        paths: paths.to_vec(),
        background,
    };
    menu_thread::prefetch(
        move || {
            if worth_prefetching(&key) {
                if let Err(error) = read_here(key, PREFETCH_AGAIN_AFTER) {
                    log::debug!("Windows menu prefetch failed: {error}");
                } else if pressed {
                    close_here();
                }
            }
        },
        if pressed {
            Duration::ZERO
        } else {
            PREFETCH_DELAY
        },
    );
}

/// The menus showing it have closed: the menu goes shortly, and a prefetch not started yet
/// is not read.
pub(in crate::platform) fn close() {
    menu_thread::post_dropping_prefetches(close_here);
}

fn close_here() {
    SESSION.with(|session| {
        if let Some(session) = session.borrow_mut().as_mut() {
            session.closed_at = Some(Instant::now());
        }
    });
}

pub(in crate::platform) fn submenu(
    session: u64,
    lazy: u32,
) -> Result<Vec<WinMenuItem>, CommandError> {
    menu_thread::call(move || fill_here(session, lazy as usize, true))?
}

pub(in crate::platform) fn invoke(
    session: u64,
    paths: &[String],
    background: bool,
    item: &WinMenuItem,
) -> Result<(), CommandError> {
    let key = Key {
        paths: paths.to_vec(),
        background,
    };
    let item = item.clone();
    menu_thread::call_retiring(move || invoke_here(session, key, &item))?
}

/// A network location or a drive that is not fixed may wait on a server or a disc: read
/// only when asked for. So is what no longer exists, such as an archive's entries.
fn worth_prefetching(key: &Key) -> bool {
    key.paths.iter().all(|path| {
        let Ok(path) = super::super::windows_shell_selection::shell_path(path) else {
            return false;
        };
        if super::super::hardware::is_network_path(&path) {
            return false;
        }
        let root: Vec<u16> = path
            .ancestors()
            .last()
            .unwrap_or(&path)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let fixed = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == DRIVE_FIXED;
        fixed && std::fs::symlink_metadata(&path).is_ok()
    })
}

fn read_here(key: Key, reuse: Duration) -> Result<NativeMenu, CommandError> {
    let reused = SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let session = session
            .as_mut()
            .filter(|session| session.key == key && session.read_at.elapsed() < reuse)?;
        session.used_at = Instant::now();
        session.closed_at = None;
        Some(session.snapshot())
    });
    if let Some(menu) = reused {
        return Ok(menu);
    }
    release();
    let session = open(key, true)?;
    let menu = session.snapshot();
    *lock(&READY) = Some(Ready {
        key: session.key.clone(),
        read_at: session.read_at,
        menu: menu.clone(),
    });
    SESSION.with(|current| *current.borrow_mut() = Some(session));
    Ok(menu)
}

fn defer_slow(label: &str) -> bool {
    lock(&SLOW).iter().any(|slow| slow == label)
}

fn note_slow(labels: Vec<String>) {
    let mut slow = lock(&SLOW);
    for label in labels {
        if !slow.contains(&label) {
            slow.push(label);
        }
    }
    let excess = slow.len().saturating_sub(SLOW_LABELS);
    slow.drain(..excess);
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads the menu of `key`. `late` leaves submenus still empty once asked, and slow ones,
/// to fill later; otherwise every submenu is read as it stands once asked.
fn open(key: Key, late: bool) -> Result<Session, CommandError> {
    let menu = context_menu_for(&key.paths, key.background, menu_thread::owner_window())?;
    MENU.with(|current| *current.borrow_mut() = Some(menu.clone()));
    let popup = query_menu(&menu, FLAGS)?;
    let options = Options {
        icons: true,
        late,
        defer: &defer_slow,
        ..Options::EAGER
    };
    let mut found_late = Vec::new();
    let read_items = || {
        let mut reader = Reader::new(&menu, options, 0);
        let items = reader.read_menu(popup.0, 0);
        note_slow(reader.slow);
        found_late = reader.lazy;
        Ok(items)
    };
    let items = if key.background {
        sharing::read_beside_folder_sharing(&key.paths, read_items)?
    } else {
        read_items()?
    };
    let now = Instant::now();
    Ok(Session {
        id: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
        directory: directory(&key),
        key,
        _popup: popup,
        menu,
        items,
        late: found_late.into_iter().map(LateSubmenu::new).collect(),
        read_at: now,
        used_at: now,
        closed_at: None,
    })
}

fn directory(key: &Key) -> Vec<u16> {
    let path = key
        .paths
        .first()
        .and_then(|path| super::super::windows_shell_selection::shell_path(path).ok());
    let folder = match &path {
        Some(path) if key.background => Some(path.as_path()),
        Some(path) => path.parent(),
        None => None,
    };
    folder
        .map(|folder| folder.as_os_str().encode_wide().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain(Some(0))
        .collect()
}

impl LateSubmenu {
    fn new(at: Lazy) -> Self {
        Self {
            at,
            items: None,
            tried: false,
        }
    }
}

impl Session {
    /// The entries, with the late submenus filled so far.
    fn snapshot(&self) -> NativeMenu {
        fn merge(items: &mut [WinMenuItem], late: &[LateSubmenu]) {
            for item in items {
                let filled = item
                    .lazy
                    .and_then(|index| late.get(index as usize))
                    .and_then(|late| late.items.as_ref())
                    .filter(|items| !items.is_empty());
                if let Some(filled) = filled {
                    item.children = filled.clone();
                    item.lazy = None;
                }
                merge(&mut item.children, late);
            }
        }
        let mut items = self.items.clone();
        merge(&mut items, &self.late);
        NativeMenu {
            session: self.id,
            items,
        }
    }
}

/// Fills late submenu `index` of menu `id` and reads it. `asked`: the user opened it, which
/// keeps the menu longer.
fn fill_here(id: u64, index: usize, asked: bool) -> Result<Vec<WinMenuItem>, CommandError> {
    let found = SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let session = session.as_mut().filter(|session| session.id == id)?;
        if asked {
            session.used_at = Instant::now();
            session.closed_at = None;
        }
        let late = session.late.get(index)?;
        Some(match &late.items {
            Some(items) => Err(items.clone()),
            None => Ok((session.menu.clone(), late.at, session.late.len())),
        })
    });
    let (menu, at, known) = match found.ok_or_else(expired)? {
        Ok(found) => found,
        Err(items) => return Ok(items),
    };
    // The session is not borrowed meanwhile: messages the extension sends while it fills
    // reach the menu through the owner window.
    let filled = fill_opening(&menu, at);
    let options = Options {
        icons: true,
        late: true,
        defer: &defer_slow,
        ..Options::EAGER
    };
    let mut reader = Reader::new(&menu, options, known);
    let items = reader.read_menu(at.menu, at.depth);
    note_slow(reader.slow);
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let Some(session) = session.as_mut().filter(|session| session.id == id) else {
            return;
        };
        session
            .late
            .extend(reader.lazy.into_iter().map(LateSubmenu::new));
        let late = &mut session.late[index];
        late.tried |= !matches!(filled, Fill::Interrupted);
        if matches!(filled, Fill::Settled) || !items.is_empty() {
            late.items = Some(items.clone());
        }
    });
    Ok(items)
}

/// Asks the extension to fill `at` as it opens, and waits while it fills: "Send to" fills
/// gradually behind a blank placeholder, done once its count stays the same a few rounds.
fn fill_opening(menu: &IContextMenu, at: Lazy) -> Fill {
    menu_read::ask_to_fill(menu, at.menu, at.position);
    if menu_read::has_text(at.menu) {
        return Fill::Settled;
    }
    let (mut last, mut stable) = (-1, 0);
    for round in 0..FILL_ROUNDS {
        if menu_thread::job_waiting() {
            return Fill::Interrupted;
        }
        menu_thread::pump_for(Duration::from_millis(30));
        menu_read::ask_to_fill(menu, at.menu, at.position);
        if !menu_read::has_text(at.menu) {
            if round + 1 >= EMPTY_ROUNDS && menu_read::item_count(at.menu) <= 0 {
                return Fill::GaveUp;
            }
            continue;
        }
        let count = menu_read::item_count(at.menu);
        if count == last {
            stable += 1;
            if stable >= 3 {
                return Fill::Settled;
            }
        } else {
            (last, stable) = (count, 0);
        }
    }
    Fill::GaveUp
}

/// While nothing is asked: lets the menu go once its menus have closed or it was kept long
/// enough, or fills its next late submenu.
pub(super) fn idle() -> menu_thread::Idle {
    let next = SESSION.with(|session| {
        let session = session.borrow();
        let session = session.as_ref()?;
        let until = match session.closed_at {
            Some(closed_at) => closed_at + CLOSED_FOR,
            None => session.used_at + KEEP_FOR,
        };
        Some(match session.late.iter().position(|late| !late.tried) {
            Some(index) if session.closed_at.is_none() => Ok((session.id, index)),
            _ => Err(until),
        })
    });
    match next {
        None => menu_thread::Idle::Wait(None),
        Some(Ok((id, index))) => {
            if let Err(error) = fill_here(id, index, false) {
                log::debug!("Cannot fill a Windows submenu ahead: {error}");
            }
            menu_thread::Idle::Worked
        }
        Some(Err(until)) => match until.checked_duration_since(Instant::now()) {
            Some(left) if !left.is_zero() => menu_thread::Idle::Wait(Some(left)),
            _ => {
                release();
                menu_thread::Idle::Wait(None)
            }
        },
    }
}

/// Hands a message of the owner window to the menu.
pub(super) fn forward(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let menu = MENU.with(|menu| menu.try_borrow().ok()?.clone())?;
    menu_read::forward_menu_message(&menu, message, wparam, lparam)
}

/// Lets the menu of this thread go.
pub(super) fn release() {
    let session = SESSION.with(|session| session.borrow_mut().take());
    if let Some(session) = &session {
        forget_ready(session.id);
    }
    drop(session);
    MENU.with(|menu| menu.borrow_mut().take());
}

/// Another menu thread may have read a later menu since.
fn forget_ready(id: u64) {
    lock(&READY).take_if(|ready| ready.menu.session == id);
}

fn invoke_here(id: u64, key: Key, item: &WinMenuItem) -> Result<(), CommandError> {
    let held = SESSION.with(|session| {
        session
            .borrow_mut()
            .take_if(|session| session.id == id && session.key == key)
    });
    if held.is_some() {
        forget_ready(id);
    }
    let result = match held {
        Some(session) => run_command(&session, item.id),
        None => {
            // Let go or replaced meanwhile: read the menu again, every submenu, and find
            // the command by what it shows, as its ID may have changed.
            release();
            open(key, false).and_then(|session| {
                let command = matching_command(&session.items, item).ok_or_else(|| {
                    CommandError::SystemError("Windows no longer offers this command".into())
                })?;
                run_command(&session, command)
            })
        }
    };
    MENU.with(|menu| menu.borrow_mut().take());
    result
}

fn matching_command(items: &[WinMenuItem], command: &WinMenuItem) -> Option<i32> {
    fn collect(items: &[WinMenuItem], command: &WinMenuItem, matches: &mut Vec<i32>) {
        for item in items {
            if item.has_submenu {
                collect(&item.children, command, matches);
            } else if item.label == command.label && item.verb == command.verb {
                matches.push(item.id);
            }
        }
    }
    let mut matches = Vec::new();
    collect(items, command, &mut matches);
    match matches.as_slice() {
        [id] => Some(*id),
        _ => None,
    }
}

fn run_command(session: &Session, id: i32) -> Result<(), CommandError> {
    let offset = u32::try_from(id)
        .ok()
        .filter(|id| (1..=0x7FFF).contains(id))
        .ok_or_else(|| CommandError::SystemError("Invalid Shell command ID".into()))?
        - 1;
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE,
        // MAKEINTRESOURCE: the command's offset from the first ID.
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectoryW: PCWSTR(session.directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // The extended structure starts with the basic one, as `cbSize` tells the menu.
    unsafe {
        session
            .menu
            .InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)
    }
    .map_err(|error| CommandError::SystemError(format!("InvokeCommand failed: {error}")))
}

#[cfg(test)]
#[path = "tests/menu_session.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/menu_timing.rs"]
mod timing;
