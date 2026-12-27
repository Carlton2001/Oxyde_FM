//! Discs put in and taken out. The drive stays, so no device interface comes or goes: Windows
//! only tells the windows (`WM_DEVICECHANGE`), hence a hidden one, on its own thread.
use crate::utils::change_signal::ChangeSignal;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowLongPtrW,
    PostMessageW, PostQuitMessage, RegisterClassW, SetWindowLongPtrW, DBTF_MEDIA,
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME, DEV_BROADCAST_HDR,
    DEV_BROADCAST_VOLUME, GWLP_USERDATA, MSG, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY,
    WM_DEVICECHANGE, WNDCLASSW, WS_POPUP,
};

/// Notifies a signal of each disc change until dropped.
pub(super) struct DiscWatch {
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl DiscWatch {
    pub(super) fn start(signal: Arc<ChangeSignal>) -> Option<Self> {
        let (ready, window) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("disc-changes".into())
            .spawn(move || run(&signal, &ready))
            .ok()?;
        match window.recv() {
            Ok(window) => Some(Self {
                window,
                thread: Some(thread),
            }),
            Err(_) => {
                log::warn!("Disc changes are not notified: no window to receive them");
                None
            }
        }
    }
}

impl Drop for DiscWatch {
    fn drop(&mut self) {
        let window = HWND(self.window as *mut _);
        // Closing destroys the window, which ends its thread.
        let closing = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take().filter(|_| closing.is_ok()) {
            let _ = thread.join();
        }
    }
}

fn run(signal: &ChangeSignal, ready: &mpsc::Sender<isize>) {
    let Some(window) = create_window() else {
        return;
    };
    // `signal` outlives the window, destroyed before the loop ends.
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, std::ptr::from_ref(signal) as isize) };
    let _ = ready.send(window.0 as isize);
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&message) };
    }
}

/// Never shown, but not a message-only window: those receive no broadcast.
fn create_window() -> Option<HWND> {
    let class = w!("OxydeDiscChanges");
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let description = WNDCLASSW {
        lpfnWndProc: Some(receive),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    // A later watch finds the class registered: ERROR_CLASS_ALREADY_EXISTS.
    let _ = unsafe { RegisterClassW(&description) };
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .ok()
}

extern "system" fn receive(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_DEVICECHANGE if unsafe { is_disc_change(wparam, lparam) } => {
            let signal = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const ChangeSignal;
            if let Some(signal) = unsafe { signal.as_ref() } {
                signal.notify();
            }
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {}
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// # Safety
/// The parameters are those of a `WM_DEVICECHANGE`, whose events of these two kinds point to
/// a `DEV_BROADCAST_HDR` that starts the structure of the type it names.
unsafe fn is_disc_change(event: WPARAM, data: LPARAM) -> bool {
    if ![DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE].contains(&(event.0 as u32)) || data.0 == 0 {
        return false;
    }
    let header = data.0 as *const DEV_BROADCAST_HDR;
    unsafe {
        (*header).dbch_devicetype == DBT_DEVTYP_VOLUME
            && (*header.cast::<DEV_BROADCAST_VOLUME>()).dbcv_flags.0 & DBTF_MEDIA.0 != 0
    }
}

#[cfg(test)]
#[path = "tests/discs.rs"]
mod tests;
