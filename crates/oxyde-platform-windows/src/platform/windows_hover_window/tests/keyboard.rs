use super::*;
use raw_window_handle::Win32WindowHandle;
use std::{cell::Cell, num::NonZeroIsize};
use windows::core::w;

thread_local! {
    /// Hit tests received by the forms of `TestWindow::form`.
    static HIT_TESTS: Cell<usize> = const { Cell::new(0) };
}

struct TestWindow(HWND);
impl TestWindow {
    fn new() -> Self {
        Self(unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Oxyde wheel test"),
                WS_POPUP,
                420,
                420,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        })
    }
    /// A window shown without being activated, that counts its hit tests.
    fn form() -> Self {
        let form = Self::new();
        unsafe {
            assert!(SetWindowSubclass(form.0, Some(count_hit_tests), SUBCLASS + 2, 0).as_bool());
            let _ = ShowWindow(form.0, SW_SHOWNOACTIVATE);
        }
        form
    }
    fn raw(&self) -> RawWindowHandle {
        RawWindowHandle::Win32(Win32WindowHandle::new(
            NonZeroIsize::new(self.0 .0 as isize).unwrap(),
        ))
    }
}
impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn count_hit_tests(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCHITTEST {
        HIT_TESTS.set(HIT_TESTS.get() + 1);
        return LRESULT(HTCLIENT as isize);
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

fn menu(owner: &TestWindow, interactive: bool) -> TestWindow {
    let menu = TestWindow::new();
    crate::platform::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), interactive).unwrap();
    menu
}

/// Shows `menu` above every other window, `offset` pixels away from the form.
fn show(menu: &TestWindow, offset: i32) {
    unsafe {
        SetWindowPos(
            menu.0,
            Some(HWND_TOPMOST),
            420 + offset,
            420,
            100,
            100,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }
    .unwrap();
}

/// The middle of the form.
const POINTER: POINT = POINT { x: 470, y: 470 };

/// The window that gets a wheel message turned at `POINTER` and queued for `form`.
fn wheel_recipient(form: &TestWindow, message: u32) -> HWND {
    let screen = LPARAM(((POINTER.y << 16) | POINTER.x) as isize);
    unsafe { PostMessageW(Some(form.0), message, WPARAM(120 << 16), screen) }.unwrap();
    let mut received = MSG::default();
    assert!(
        unsafe { PeekMessageW(&mut received, Some(form.0), message, message, PM_REMOVE) }.as_bool()
    );
    received.hwnd
}

// One test for both, as they would cover each other's windows.
#[test]
fn the_wheel_goes_to_the_shown_menu_under_the_pointer_and_hidden_ones_cost_no_hit_test() {
    let form = TestWindow::form();
    let kept = menu(&form, true);
    let completion = menu(&form, false);
    HIT_TESTS.set(0);
    assert!(menu_under(POINTER).is_none());
    assert_eq!(HIT_TESTS.get(), 0);
    // Shown elsewhere, only looking for the window tells that the menu is not there.
    show(&kept, 200);
    HIT_TESTS.set(0);
    assert!(menu_under(POINTER).is_none());
    assert_ne!(HIT_TESTS.get(), 0);
    let _ = unsafe { ShowWindow(kept.0, SW_HIDE) };

    for message in [WM_MOUSEWHEEL, WM_MOUSEHWHEEL] {
        assert_eq!(wheel_recipient(&form, message), form.0);
        // A completion list leaves the keyboard to its field, but takes the wheel.
        for menu in [&kept, &completion] {
            show(menu, 0);
            assert_eq!(wheel_recipient(&form, message), menu.0);
            show(menu, 200);
            assert_eq!(wheel_recipient(&form, message), form.0);
            let _ = unsafe { ShowWindow(menu.0, SW_HIDE) };
            assert_eq!(wheel_recipient(&form, message), form.0);
        }
    }
}
