//! OLE sessions run from a posted message, outside any GPUI App/Window borrow.
mod data;
mod promised;
mod shell_ids;
mod streams;
mod target;
use super::{FileDragFeedback, FileDragItems, FileDropEffect, PromisedFiles};
use raw_window_handle::RawWindowHandle;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};
pub(super) use target::install_target;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::IDataObject, Ole::*, SystemServices::*},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetCapture, ReleaseCapture, VK_LBUTTON, VK_RBUTTON,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};

const SUBCLASS: usize = 0x4f585947;
const START: u32 = WM_APP + 0x361;
const PLACE: u32 = START + 1;
const DISMISS: u32 = PLACE + 1;
type Feedback = Rc<RefCell<Box<dyn FnMut(FileDragFeedback)>>>;
struct Pending {
    paths: Vec<String>,
    items: FileDragItems,
    /// Dragged with the secondary button: the target asks what to do with the files.
    secondary: bool,
    promised: Option<PromisedFiles>,
    feedback: Feedback,
}
#[derive(Clone, Copy)]
struct Placement {
    size: [f32; 2],
    /// Transparent shadow margin on each side, included in `size`.
    inset: f32,
    scale: f32,
    native: bool,
    /// Where the pointer holds the visible ghost, in logical pixels from its corner.
    grip: Option<[f32; 2]>,
}
thread_local! {
    static PENDING: RefCell<HashMap<isize, Pending>> = RefCell::new(HashMap::new());
    static PLACEMENTS: RefCell<HashMap<isize, Placement>> = RefCell::new(HashMap::new());
    static DISMISSED: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    /// A session runs, its drag loop or the writing of its files.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn hwnd(raw: RawWindowHandle) -> std::result::Result<HWND, String> {
    match raw {
        RawWindowHandle::Win32(raw) => Ok(HWND(raw.hwnd.get() as *mut _)),
        _ => Err("File dragging requires a Win32 window".into()),
    }
}

pub(super) fn effect(effect: DROPEFFECT) -> FileDropEffect {
    if effect.0 & DROPEFFECT_MOVE.0 != 0 {
        FileDropEffect::Move
    } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
        FileDropEffect::Copy
    } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
        FileDropEffect::Link
    } else {
        FileDropEffect::None
    }
}

pub(super) fn pointer_outside(raw: RawWindowHandle) -> bool {
    let Ok(owner) = hwnd(raw) else {
        return false;
    };
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    let target = unsafe { WindowFromPoint(point) };
    unsafe { GetAncestor(target, GA_ROOTOWNER) != GetAncestor(owner, GA_ROOTOWNER) }
}

pub(super) fn read_items(paths: &[String]) -> FileDragItems {
    shell_ids::read(paths)
}

pub(super) fn queue(
    raw: RawWindowHandle,
    paths: Vec<String>,
    items: FileDragItems,
    secondary: bool,
    promised: Option<PromisedFiles>,
    callback: Box<dyn FnMut(FileDragFeedback)>,
) -> std::result::Result<(), String> {
    if paths.is_empty()
        || paths.iter().any(|path| {
            crate::utils::path_text::wide(path).is_err()
                || !std::path::Path::new(path).is_absolute()
        })
    {
        return Err("Invalid file drag paths".into());
    }
    if RUNNING.get() {
        return Err("A native file drag is already running".into());
    }
    let window = hwnd(raw)?;
    if !unsafe { SetWindowSubclass(window, Some(subclass), SUBCLASS, 0) }.as_bool() {
        return Err("Cannot install native drag session".into());
    }
    let inserted = PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        if pending.contains_key(&(window.0 as isize)) {
            return false;
        }
        pending.insert(
            window.0 as isize,
            Pending {
                paths,
                items,
                secondary,
                promised,
                feedback: Rc::new(RefCell::new(callback)),
            },
        );
        true
    });
    if !inserted {
        return Err("A native file drag is already pending".into());
    }
    if let Err(error) = unsafe { PostMessageW(Some(window), START, WPARAM(0), LPARAM(0)) } {
        PENDING.with(|pending| pending.borrow_mut().remove(&(window.0 as isize)));
        return Err(error.to_string());
    }
    Ok(())
}

pub(super) fn place_ghost(
    raw: RawWindowHandle,
    size: [f32; 2],
    inset: f32,
    scale: f32,
    native: bool,
    grip: Option<[f32; 2]>,
) -> std::result::Result<(), String> {
    let window = hwnd(raw)?;
    if DISMISSED.with(|dismissed| dismissed.borrow().contains(&(window.0 as isize))) {
        return Ok(());
    }
    if !unsafe { SetWindowSubclass(window, Some(subclass), SUBCLASS, 0) }.as_bool() {
        return Err("Cannot place native drag ghost".into());
    }
    let pending = PLACEMENTS.with(|placements| {
        placements
            .borrow_mut()
            .insert(
                window.0 as isize,
                Placement {
                    size,
                    inset,
                    scale,
                    native,
                    grip,
                },
            )
            .is_some()
    });
    if pending {
        return Ok(());
    }
    if let Err(error) = unsafe { PostMessageW(Some(window), PLACE, WPARAM(0), LPARAM(0)) } {
        PLACEMENTS.with(|placements| placements.borrow_mut().remove(&(window.0 as isize)));
        return Err(error.to_string());
    }
    Ok(())
}

pub(super) fn dismiss_ghost(raw: RawWindowHandle) -> std::result::Result<(), String> {
    let window = hwnd(raw)?;
    if !unsafe { SetWindowSubclass(window, Some(subclass), SUBCLASS, 0) }.as_bool() {
        return Err("Cannot dismiss native drag ghost".into());
    }
    // Invalidate synchronously, but perform native hiding outside GPUI's borrow.
    // Late measurements and already-posted PLACE messages must never show it again.
    DISMISSED.with(|dismissed| dismissed.borrow_mut().insert(window.0 as isize));
    PLACEMENTS.with(|placements| placements.borrow_mut().remove(&(window.0 as isize)));
    unsafe { PostMessageW(Some(window), DISMISS, WPARAM(0), LPARAM(0)) }
        .map_err(|error| error.to_string())
}

/// Hides the ghost until its next placement: a placement already posted finds nothing,
/// and the hiding, posted after it, comes last.
pub(super) fn hide_ghost(raw: RawWindowHandle) -> std::result::Result<(), String> {
    let window = hwnd(raw)?;
    if !unsafe { SetWindowSubclass(window, Some(subclass), SUBCLASS, 0) }.as_bool() {
        return Err("Cannot hide native drag ghost".into());
    }
    PLACEMENTS.with(|placements| placements.borrow_mut().remove(&(window.0 as isize)));
    unsafe { PostMessageW(Some(window), DISMISS, WPARAM(0), LPARAM(0)) }
        .map_err(|error| error.to_string())
}

fn flush_placements() {
    let windows =
        PLACEMENTS.with(|placements| placements.borrow().keys().copied().collect::<Vec<_>>());
    // Follow the pointer at each feedback, without waiting for the modal OLE loop
    // to dispatch the posted message; the posted one then finds nothing to place.
    for window in windows {
        let _ = unsafe {
            SendMessageW(
                HWND(window as *mut _),
                PLACE,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            )
        };
    }
}

fn flush_dismissals() {
    let windows =
        DISMISSED.with(|dismissed| dismissed.borrow().iter().copied().collect::<Vec<_>>());
    // The feedback callback has released GPUI. Hide now, before entering a
    // foreign Drop which may block without pumping our posted window messages.
    for window in windows {
        let _ = unsafe {
            SendMessageW(
                HWND(window as *mut _),
                DISMISS,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            )
        };
    }
}

/// Lets the pointer through the ghost for every process. Its hit test does so only for
/// Oxyde's thread: the taskbar, finding the ghost under the pointer, refuses the drop.
fn pass_through(window: HWND) {
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    let wanted = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
    if style & wanted == wanted {
        return;
    }
    unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, (style | wanted) as isize) };
    // A layered window stays invisible until its opacity is set.
    if let Err(error) = unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) } {
        log::warn!("Cannot let the pointer through the drag ghost: {error}");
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
    if message == START {
        let pending = PENDING.with(|pending| pending.borrow_mut().remove(&(window.0 as isize)));
        if let Some(pending) = pending {
            run(window, pending);
        }
        return LRESULT(0);
    }
    if message == PLACE {
        let placement =
            PLACEMENTS.with(|placements| placements.borrow_mut().remove(&(window.0 as isize)));
        if let Some(placement) = placement {
            let mut point = POINT::default();
            if unsafe { GetCursorPos(&mut point) }.is_ok() {
                // Use the cursor monitor's DPI once GPUI observes WM_DPICHANGED.
                let scale = placement.scale.max(0.1);
                let z = if placement.native {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let width = (placement.size[0] * scale).ceil() as i32;
                let height = (placement.size[1] * scale).ceil() as i32;
                // The visible ghost keeps its distances to the cursor and the work area; only
                // its transparent shadow margin may reach past them.
                let inset = (placement.inset * scale).round() as i32;
                let mut x = point.x + (12.0 * scale) as i32 - inset;
                let mut y = point.y + (4.0 * scale) as i32 - inset;
                use windows::Win32::Graphics::Gdi::{
                    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
                };
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                // Held by the pointer, it goes wherever the pointer goes, as in its window.
                if let Some([grip_x, grip_y]) = placement.grip {
                    x = point.x - (grip_x * scale).round() as i32 - inset;
                    y = point.y - (grip_y * scale).round() as i32 - inset;
                } else if unsafe {
                    GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut info)
                }
                .as_bool()
                {
                    if x + width - inset > info.rcWork.right {
                        x = point.x - width + inset - (12.0 * scale) as i32;
                    }
                    if y + height - inset > info.rcWork.bottom {
                        y = point.y - height + inset - (4.0 * scale) as i32;
                    }
                    x = x.clamp(
                        info.rcWork.left - inset,
                        (info.rcWork.right - width + inset).max(info.rcWork.left - inset),
                    );
                    y = y.clamp(
                        info.rcWork.top - inset,
                        (info.rcWork.bottom - height + inset).max(info.rcWork.top - inset),
                    );
                }
                pass_through(window);
                let _ = unsafe {
                    SetWindowPos(
                        window,
                        Some(z),
                        x,
                        y,
                        width,
                        height,
                        // Its owner stays where it is: a window raised in
                        // front of it during a drag stays there.
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                    )
                };
            }
        }
        return LRESULT(0);
    }
    if message == DISMISS {
        let _ = unsafe {
            SetWindowPos(
                window,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW | SWP_NOOWNERZORDER,
            )
        };
        return LRESULT(0);
    }
    if message == WM_NCDESTROY {
        PENDING.with(|pending| pending.borrow_mut().remove(&(window.0 as isize)));
        PLACEMENTS.with(|placements| placements.borrow_mut().remove(&(window.0 as isize)));
        DISMISSED.with(|dismissed| dismissed.borrow_mut().remove(&(window.0 as isize)));
        let _ = unsafe { RemoveWindowSubclass(window, Some(subclass), id) };
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// Whether the pointer is over a taskbar that labels the action it would take or its
/// refusal. Only the Windows 11 taskbar draws that label itself; Windows 10 relies on
/// the source's drag image, so the ghost stays there.
fn over_taskbar() -> bool {
    static LABELS_DRAGS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*LABELS_DRAGS
        .get_or_init(|| super::windows_registry::windows_build().is_none_or(|build| build >= 22000))
    {
        return false;
    }
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return false;
    }
    let root = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
    let mut class = [0u16; 32];
    let length = unsafe { GetClassNameW(root, &mut class) }.max(0) as usize;
    matches!(
        String::from_utf16_lossy(&class[..length]).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

#[implement(IDropSource)]
struct Source {
    feedback: Feedback,
    owner: HWND,
    preview_dismissed: Cell<bool>,
    /// The drag holds the secondary button: the other one cancels it.
    secondary: bool,
    /// What the target last answered.
    effect: Cell<DROPEFFECT>,
    /// Files to write at a release over another application.
    promised: Option<promised::Promise>,
    writing: Cell<bool>,
}
#[allow(non_snake_case)]
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        let (held, other) = if self.secondary {
            (MK_RBUTTON, MK_LBUTTON)
        } else {
            (MK_LBUTTON, MK_RBUTTON)
        };
        // The writing dispatches messages: the drag loop holds until it ends.
        if self.writing.get() {
            return S_OK;
        }
        let mut result = if escape.as_bool()
            || keys.0 & other.0 != 0
            || !unsafe { IsWindow(Some(self.owner)) }.as_bool()
        {
            DRAGDROP_S_CANCEL
        } else if keys.0 & held.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        };
        if result != S_OK && !self.preview_dismissed.replace(true) {
            (self.feedback.borrow_mut())(FileDragFeedback {
                effect: FileDropEffect::None,
                dismiss_preview: true,
                finished: false,
                cancelled: result == DRAGDROP_S_CANCEL,
                delete_sources: false,
                target_draws_action: false,
            });
            flush_dismissals();
        }
        // A release that a target takes, unless it is Oxyde's own.
        if let Some(promised) = self.promised.as_ref().filter(|_| {
            result == DRAGDROP_S_DROP
                && self.effect.get() != DROPEFFECT_NONE
                && promised::own_over().is_none()
        }) {
            self.writing.set(true);
            if !promised.write(self.owner) {
                result = DRAGDROP_S_CANCEL;
            }
            self.writing.set(false);
        }
        result
    }
    fn GiveFeedback(&self, current: DROPEFFECT) -> HRESULT {
        self.effect.set(current);
        (self.feedback.borrow_mut())(FileDragFeedback {
            // Over its own windows, Oxyde moves members that OLE only lets it copy.
            effect: promised::own_over().unwrap_or_else(|| effect(current)),
            dismiss_preview: self.preview_dismissed.get(),
            finished: false,
            cancelled: false,
            delete_sources: false,
            target_draws_action: over_taskbar(),
        });
        flush_placements();
        // Preserve the existing pointer. The ghost carries the negotiated action.
        S_OK
    }
}

fn run(window: HWND, pending: Pending) {
    let mut result = FileDragFeedback {
        effect: FileDropEffect::None,
        dismiss_preview: true,
        finished: true,
        cancelled: true,
        delete_sources: false,
        target_draws_action: false,
    };
    // Release can arrive between promotion and this posted message. Never start a
    // new drag after that release, including after switching applications.
    // The physical button the drag holds: the primary one is the physical right one when
    // the buttons are swapped, and the secondary one the left.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let held = if swapped != pending.secondary {
        VK_RBUTTON
    } else {
        VK_LBUTTON
    };
    let feedback = pending.feedback.clone();
    if unsafe { GetAsyncKeyState(held.0 as i32) } < 0 && unsafe { IsWindow(Some(window)) }.as_bool()
    {
        RUNNING.set(true);
        result = session(window, pending);
        RUNNING.set(false);
    }
    (feedback.borrow_mut())(result);
    flush_dismissals();
}

/// The drag loop of `pending`, from the window that holds its button.
fn session(window: HWND, pending: Pending) -> FileDragFeedback {
    if unsafe { GetCapture() } == window {
        let _ = unsafe { ReleaseCapture() };
    }
    let mut formats = BTreeMap::from([(
        CF_HDROP.0,
        super::windows_clipboard_write::file_bytes(&pending.paths),
    )]);
    if let Some(ids) = pending.items.0 {
        formats.insert(data::registered(w!("Shell IDList Array")), ids);
    }
    // Files written for the drag are copies: the target never moves them.
    let allowed = if pending.promised.is_some() {
        formats.insert(
            data::registered(w!("Preferred DropEffect")),
            DROPEFFECT_COPY.0.to_le_bytes().to_vec(),
        );
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
    };
    let formats = Rc::new(RefCell::new(formats));
    let object: IDataObject = data::FileData {
        formats: formats.clone(),
    }
    .into();
    let (promised, _session) = pending
        .promised
        .map(|promised| promised::Promise::new(promised, &object, formats.clone()))
        .unzip();
    let copies = promised.is_some();
    let source: IDropSource = Source {
        feedback: pending.feedback,
        owner: window,
        preview_dismissed: Cell::new(false),
        secondary: pending.secondary,
        effect: Cell::new(DROPEFFECT_NONE),
        promised,
        writing: Cell::new(false),
    }
    .into();
    let performed = data::registered(w!("Performed DropEffect"));
    let mut current = DROPEFFECT_NONE;
    let status = unsafe { DoDragDrop(&object, &source, allowed, &mut current) };
    let cancelled = status != DRAGDROP_S_DROP;
    let reported = formats
        .borrow()
        .get(&performed)
        .and_then(|bytes| bytes.get(..4))
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()));
    FileDragFeedback {
        effect: effect(current),
        dismiss_preview: true,
        finished: true,
        cancelled,
        // Optimized Shell targets have already moved the files themselves. Only
        // the explicit unoptimized move acknowledgement permits source cleanup.
        delete_sources: !copies
            && !cancelled
            && current == DROPEFFECT_MOVE
            && reported == Some(DROPEFFECT_MOVE.0),
        target_draws_action: false,
    }
}

#[cfg(test)]
#[path = "windows_file_drag/tests/data.rs"]
mod tests;

#[cfg(test)]
#[path = "windows_file_drag/tests/preview.rs"]
mod preview_tests;

#[cfg(test)]
#[path = "windows_file_drag/tests/secondary.rs"]
mod secondary_tests;

#[cfg(test)]
#[path = "windows_file_drag/tests/promised.rs"]
mod promised_tests;
