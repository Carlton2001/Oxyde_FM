//! Drags of items that exist only once written, as archive members: named where they
//! will be, they are written at the release over another application, before OLE hands
//! them the drop, as 7-Zip does. Oxyde's own windows take the members themselves.
use super::data::Formats;
use crate::platform::{FileDropEffect, PromisedFiles, PromisedOutcome};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::IDataObject, Ole::CF_HDROP},
        UI::{Input::KeyboardAndMouse::ReleaseCapture, WindowsAndMessaging::*},
    },
};

/// The members dragged on this thread.
struct Own {
    /// The identity of their data object.
    object: usize,
    members: Vec<String>,
    /// While over an Oxyde window: what a release there does.
    over: Option<FileDropEffect>,
}

thread_local! {
    static OWN: RefCell<Option<Own>> = const { RefCell::new(None) };
}

fn identity(object: &IDataObject) -> Option<usize> {
    Some(object.cast::<IUnknown>().ok()?.as_raw() as usize)
}

/// The members carried by `object`, when it is the drag this thread runs.
pub(super) fn own_members(object: &IDataObject) -> Option<Vec<String>> {
    let identity = identity(object)?;
    OWN.with_borrow(|own| {
        own.as_ref()
            .filter(|own| own.object == identity)
            .map(|own| own.members.clone())
    })
}

/// Tells whether the drag of members is over an Oxyde window, and what that window does.
pub(super) fn set_own_over(over: Option<FileDropEffect>) {
    OWN.with_borrow_mut(|own| {
        if let Some(own) = own {
            own.over = over;
        }
    });
}

pub(super) fn own_over() -> Option<FileDropEffect> {
    OWN.with_borrow(|own| own.as_ref().and_then(|own| own.over))
}

type Writing = Box<dyn FnOnce(Rc<PromisedOutcome>)>;

/// The writing a session still owes to its data object.
pub(super) struct Promise {
    write: Cell<Option<Writing>>,
    formats: Formats,
}

/// Forgets the members once their session ends.
pub(super) struct Session;
impl Drop for Session {
    fn drop(&mut self) {
        OWN.with_borrow_mut(|own| *own = None);
    }
}

impl Promise {
    pub(super) fn new(
        promised: PromisedFiles,
        object: &IDataObject,
        formats: Formats,
    ) -> (Self, Session) {
        let own = identity(object).map(|object| Own {
            object,
            members: promised.members,
            over: None,
        });
        OWN.with_borrow_mut(|current| *current = own);
        let promise = Self {
            write: Cell::new(Some(promised.write)),
            formats,
        };
        (promise, Session)
    }

    /// Writes the files and names them in the data object; false when there is nothing to
    /// give. Runs inside the drag loop, so in a message loop of its own: Oxyde goes on,
    /// with its progress and its cancel.
    pub(super) fn write(&self, owner: HWND) -> bool {
        let Some(write) = self.write.take() else {
            return false;
        };
        let outcome = Rc::new(PromisedOutcome::default());
        write(outcome.clone());
        // The drag loop holds the capture: without it, Oxyde's windows take clicks.
        let _ = unsafe { ReleaseCapture() };
        let written = wait(&outcome, owner);
        if written.is_empty() {
            return false;
        }
        self.formats.borrow_mut().insert(
            CF_HDROP.0,
            super::super::windows_clipboard_write::file_bytes(&written),
        );
        true
    }
}

/// GPUI takes its key presses in its own loop: this one hands them to the window, which
/// answers 1 when it took one (`vendor/gpui_windows/README.oxyde.md`).
fn taken_by_gpui(message: &MSG) -> bool {
    static KEY_DOWN: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| unsafe {
        RegisterWindowMessageW(w!("Oxyde.GpuiModalKeyDown"))
    });
    matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && !message.hwnd.is_invalid()
        && unsafe {
            SendMessageW(
                message.hwnd,
                *KEY_DOWN,
                Some(message.wParam),
                Some(message.lParam),
            )
        }
        .0 == 1
}

/// Runs messages until `outcome` is told, or the window the drag came from is gone.
fn wait(outcome: &PromisedOutcome, owner: HWND) -> Vec<String> {
    let mut message = MSG::default();
    loop {
        if let Some(written) = outcome.take() {
            return written;
        }
        if !unsafe { IsWindow(Some(owner)) }.as_bool() {
            break;
        }
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            0 => {
                unsafe { PostQuitMessage(message.wParam.0 as i32) };
                break;
            }
            -1 => break,
            _ if taken_by_gpui(&message) => {}
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    }
    outcome.abandon();
    Vec::new()
}
