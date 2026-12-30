use super::*;
use raw_window_handle::Win32WindowHandle;
use std::num::NonZeroIsize;
use windows::core::w;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};

struct TestWindow(HWND);
impl TestWindow {
    fn new() -> Self {
        Self::with_style(WS_POPUP)
    }
    fn with_style(style: WINDOW_STYLE) -> Self {
        Self(unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Oxyde hover test"),
                style,
                0,
                0,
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

/// The keyboard as `windows` must leave it. The active window and the focus are those of this
/// thread alone; any other program may change the foreground meanwhile, but not to one of them.
struct Keyboard<const N: usize> {
    windows: [HWND; N],
    active: HWND,
    focus: HWND,
}
impl<const N: usize> Keyboard<N> {
    fn before(windows: [&TestWindow; N]) -> Self {
        let keyboard = Self {
            windows: windows.map(|window| window.0),
            active: unsafe { GetActiveWindow() },
            focus: unsafe { GetFocus() },
        };
        assert!(!keyboard.windows.contains(&keyboard.active));
        keyboard
    }
    fn assert_left_alone(&self) {
        assert_eq!(unsafe { GetActiveWindow() }, self.active);
        assert_eq!(unsafe { GetFocus() }, self.focus);
        let foreground = unsafe { GetForegroundWindow() };
        assert!(!self.windows.contains(&foreground), "took the foreground");
    }
}

fn apply_pending(window: HWND) {
    unsafe {
        let mut message = MSG::default();
        while PeekMessageW(
            &mut message,
            Some(window),
            APPLY_PLACEMENT,
            INITIALIZE_WINDOW,
            PM_REMOVE,
        )
        .as_bool()
        {
            DispatchMessageW(&message);
        }
    }
}

#[test]
fn hover_is_passive_owned_mouse_transparent_and_not_globally_topmost() {
    let owner = TestWindow::new();
    let hover = TestWindow::new();
    super::super::windows_window_owner::set_owner(hover.0, owner.0).unwrap();
    configure(hover.raw()).unwrap();
    apply_pending(hover.0);
    unsafe {
        let style = GetWindowLongPtrW(hover.0, GWL_EXSTYLE) as u32;
        assert_ne!(style & WS_EX_TOOLWINDOW.0, 0);
        assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
        assert_eq!(style & (WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0), 0);
        assert_eq!(GetWindow(hover.0, GW_OWNER).unwrap(), owner.0);
        assert_eq!(
            SendMessageW(hover.0, WM_NCHITTEST, None, None).0,
            HTTRANSPARENT as isize
        );
        assert_eq!(
            SendMessageW(hover.0, WM_MOUSEACTIVATE, None, None).0,
            MA_NOACTIVATE as isize
        );
        let keyboard = Keyboard::before([&owner, &hover]);
        place(hover.raw(), Some((120.0, 80.0, 0.0)), 1.0).unwrap();
        apply_pending(hover.0);
        assert!(IsWindowVisible(hover.0).as_bool());
        keyboard.assert_left_alone();
        let mut bounds = windows::Win32::Foundation::RECT::default();
        GetWindowRect(hover.0, &mut bounds).unwrap();
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).unwrap();
        assert!(
            !(cursor.x >= bounds.left
                && cursor.x < bounds.right
                && cursor.y >= bounds.top
                && cursor.y < bounds.bottom)
        );
        place(hover.raw(), None, 1.0).unwrap();
        apply_pending(hover.0);
        assert!(!shown(hover.0));
    }
}

#[test]
fn preparing_a_hover_leaves_its_owner_behind_a_window_that_came_in_front() {
    let owner = TestWindow::new();
    let front = TestWindow::new();
    let below = |window: HWND| {
        std::iter::successors(Some(window), |window| {
            unsafe { GetWindow(*window, GW_HWNDNEXT) }.ok()
        })
        .any(|window| window == owner.0)
    };
    for window in [owner.0, front.0] {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe { SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags) }.unwrap();
    }
    assert!(below(front.0));
    let hover = TestWindow::new();
    super::super::windows_window_owner::set_owner(hover.0, owner.0).unwrap();
    configure(hover.raw()).unwrap();
    apply_pending(hover.0);
    assert!(below(front.0));
}

#[test]
fn placements_are_deferred_coalesced_and_cancelled_by_hide() {
    let hover = TestWindow::new();
    configure(hover.raw()).unwrap();
    place(hover.raw(), Some((120.0, 80.0, 0.0)), 1.0).unwrap();
    place(hover.raw(), Some((180.0, 100.0, 0.0)), 1.0).unwrap();
    assert!(!shown(hover.0));
    PENDING.with(|pending| {
        assert_eq!(
            pending.borrow().get(&(hover.0 .0 as isize)).unwrap().size,
            Some((180.0, 100.0, 0.0))
        )
    });
    apply_pending(hover.0);
    let mut bounds = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(hover.0, &mut bounds) }.unwrap();
    assert_eq!(
        (bounds.right - bounds.left, bounds.bottom - bounds.top),
        (180, 100)
    );
    place(hover.raw(), Some((200.0, 120.0, 0.0)), 1.0).unwrap();
    place(hover.raw(), None, 1.0).unwrap();
    apply_pending(hover.0);
    assert!(!shown(hover.0));
    PENDING.with(|pending| assert!(!pending.borrow().contains_key(&(hover.0 .0 as isize))));
}

#[test]
fn visible_frame_stays_12_pixels_from_cursor_excluding_shadow_margin() {
    for scale in [1, 2] {
        let cursor = 500 * scale;
        let extent = 300 * scale;
        let inset = 32 * scale;
        let gap = 12 * scale;
        let origin = axis_origin(cursor, extent, 0, 2000 * scale, gap, inset);
        assert_eq!(origin + inset - cursor, gap);
        let cursor = 1900 * scale;
        let origin = axis_origin(cursor, extent, 0, 2000 * scale, gap, inset);
        assert_eq!(cursor - (origin + extent - inset), gap);
    }
    let origin = axis_origin(-1000, 300, -1920, 0, 12, 32);
    assert_eq!(origin + 32 - (-1000), 12);
    assert_eq!(axis_origin(0, 300, 0, 800, 12, 32), 0);
}

#[test]
fn interactive_menu_receives_mouse_and_submenus_share_the_same_family() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    let child = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    super::super::windows_window_owner::set_owner(child.0, menu.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
    configure_menu(child.raw(), menu.raw(), owner.raw(), true).unwrap();
    apply_pending(menu.0);
    apply_pending(child.0);
    assert_eq!(unsafe { root_owner(child.0) }, owner.0);
    let style = unsafe { GetWindowLongPtrW(menu.0, GWL_EXSTYLE) } as u32;
    assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
    assert_eq!(style & WS_EX_TOPMOST.0, 0);
    assert_eq!(
        unsafe { SendMessageW(menu.0, WM_MOUSEACTIVATE, None, None) }.0,
        MA_NOACTIVATE as isize
    );
    assert_ne!(
        unsafe { SendMessageW(menu.0, WM_NCHITTEST, None, None) }.0,
        HTTRANSPARENT as isize
    );
    unsafe {
        SendMessageW(
            menu.0,
            WM_ACTIVATE,
            Some(WPARAM(WA_INACTIVE as usize)),
            Some(LPARAM(child.0 .0 as isize)),
        );
    }
    let mut message = MSG::default();
    assert!(
        !unsafe { PeekMessageW(&mut message, Some(menu.0), WM_CLOSE, WM_CLOSE, PM_REMOVE) }
            .as_bool()
    );
}

#[test]
fn parent_click_closes_child_menus_before_the_parent_handles_the_click() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
    unsafe {
        SendMessageW(owner.0, WM_LBUTTONDOWN, None, None);
    }
    assert!(!unsafe { IsWindow(Some(menu.0)) }.as_bool());
    MENUS.with(|menus| assert!(!menus.borrow().contains(&(menu.0 .0 as isize))));
    COORDINATE_OWNERS.with(|owners| assert!(!owners.borrow().contains_key(&(menu.0 .0 as isize))));
}

#[test]
fn popup_points_round_trip_through_the_coordinate_owner() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    configure(menu.raw()).unwrap();
    let point = point_to_owner(menu.raw(), owner.raw(), (12.0, 20.0)).unwrap();
    assert_eq!(point, (12.0, 20.0));
    set_anchor(menu.raw(), Some((20.0, 30.0, 18.0, 24.0)), false, false).unwrap();
    ANCHORS.with(|anchors| {
        assert_eq!(
            anchors.borrow().get(&(menu.0 .0 as isize)).unwrap().0,
            (20.0, 30.0, 18.0, 24.0)
        )
    });
}

#[test]
fn menu_shadow_does_not_intercept_pointer_input() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
    apply_pending(menu.0);
    set_anchor(menu.raw(), Some((200.0, 200.0, 40.0, 20.0)), false, false).unwrap();
    let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(menu.0) } as f32 / 96.0;
    place(menu.raw(), Some((200.0, 100.0, 16.0)), scale).unwrap();
    apply_pending(menu.0);
    let mut bounds = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(menu.0, &mut bounds) }.unwrap();
    let hit = |offset: i32| {
        let x = bounds.left + offset;
        let y = bounds.top + offset;
        let coordinates = (x as u16 as u32) | ((y as u16 as u32) << 16);
        unsafe {
            SendMessageW(
                menu.0,
                WM_NCHITTEST,
                None,
                Some(LPARAM(coordinates as isize)),
            )
        }
        .0
    };
    assert_eq!(hit(1), HTTRANSPARENT as isize);
    assert_eq!(hit((20.0 * scale).ceil() as i32), HTCLIENT as isize);
}

#[test]
fn invalid_anchors_are_rejected_without_overwriting_the_valid_reference() {
    let menu = TestWindow::new();
    configure(menu.raw()).unwrap();
    set_anchor(menu.raw(), Some((20.0, 30.0, 18.0, 24.0)), false, false).unwrap();
    assert!(set_anchor(menu.raw(), Some((f32::NAN, 0.0, 1.0, 1.0)), false, false).is_err());
    assert!(set_anchor(menu.raw(), Some((0.0, 0.0, -1.0, 1.0)), false, false).is_err());
    ANCHORS.with(|anchors| {
        assert_eq!(
            anchors.borrow().get(&(menu.0 .0 as isize)).unwrap().0,
            (20.0, 30.0, 18.0, 24.0)
        )
    });
}

#[test]
fn popup_coordinates_account_for_different_owner_and_menu_origins() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    unsafe {
        SetWindowPos(
            owner.0,
            None,
            200,
            200,
            100,
            100,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .unwrap();
        SetWindowPos(
            menu.0,
            None,
            300,
            400,
            100,
            100,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .unwrap();
    }
    let owner_scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(owner.0) } as f32 / 96.0;
    assert_eq!(
        point_to_owner(menu.raw(), owner.raw(), (0.0, 0.0)).unwrap(),
        (100.0 / owner_scale, 200.0 / owner_scale)
    );
}

#[test]
fn element_anchor_places_the_visible_frame_below_the_element() {
    let owner = TestWindow::new();
    // Match GPUI's WindowKind::PopUp creation style rather than using an
    // already borderless test window, which hid the non-client offset.
    let hover = TestWindow::with_style(WINDOW_STYLE(0));
    super::super::windows_window_owner::set_owner(hover.0, owner.0).unwrap();
    configure(hover.raw()).unwrap();
    let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(owner.0) } as f32 / 96.0;
    let monitor = unsafe {
        windows::Win32::Graphics::Gdi::MonitorFromWindow(owner.0, MONITOR_DEFAULTTONEAREST)
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    assert!(unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool());
    // Close-to-edge anchors must not be shifted by the transparent inset.
    for offset in [0, 8, (info.rcWork.right - info.rcWork.left) / 3] {
        let mut reference = POINT {
            x: info.rcWork.left + offset,
            y: info.rcWork.top + (info.rcWork.bottom - info.rcWork.top) / 3,
        };
        let screen_reference = reference;
        assert!(
            unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(owner.0, &mut reference) }
                .as_bool()
        );
        set_anchor(
            hover.raw(),
            Some((
                reference.x as f32 / scale,
                reference.y as f32 / scale,
                40.0,
                20.0,
            )),
            false,
            false,
        )
        .unwrap();
        place(hover.raw(), Some((160.0, 100.0, 16.0)), scale).unwrap();
        apply_pending(hover.0);
        let mut bounds = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(hover.0, &mut bounds) }.unwrap();
        let mut client_origin = POINT::default();
        unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(hover.0, &mut client_origin) }
            .ok()
            .unwrap();
        assert_eq!(
            (client_origin.x, client_origin.y),
            (bounds.left, bounds.top)
        );
        assert_eq!(
            client_origin.x + (16.0 * scale).round() as i32,
            screen_reference.x
        );
        assert_eq!(
            client_origin.y + (16.0 * scale).round() as i32,
            screen_reference.y + (20.0 * scale).round() as i32 + (4.0 * scale).round() as i32
        );
    }
}

#[test]
fn clicking_menu_anchor_leaves_the_toggle_to_the_owner() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
    let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(owner.0) } as f32 / 96.0;
    let mut cursor = POINT::default();
    unsafe { GetCursorPos(&mut cursor) }.unwrap();
    assert!(
        unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(owner.0, &mut cursor) }.as_bool()
    );
    set_anchor(
        menu.raw(),
        Some((
            cursor.x as f32 / scale - 8.0,
            cursor.y as f32 / scale - 8.0,
            32.0,
            32.0,
        )),
        false,
        true,
    )
    .unwrap();
    unsafe { SendMessageW(owner.0, WM_LBUTTONDOWN, None, None) };
    assert!(unsafe { IsWindow(Some(menu.0)) }.as_bool());
    // Without a button area the native dismissal would precede the toggle
    // and make it reopen the menu, as with the old point anchor.
    set_anchor(menu.raw(), None, false, false).unwrap();
    unsafe { SendMessageW(owner.0, WM_LBUTTONDOWN, None, None) };
    assert!(!unsafe { IsWindow(Some(menu.0)) }.as_bool());
}

#[test]
fn nonclient_owner_clicks_close_menus_even_over_the_anchor() {
    for message in [
        WM_NCLBUTTONDOWN,
        WM_NCRBUTTONDOWN,
        WM_NCMBUTTONDOWN,
        WM_NCXBUTTONDOWN,
    ] {
        let owner = TestWindow::new();
        let menu = TestWindow::new();
        super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
        configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
        let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(owner.0) } as f32 / 96.0;
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor) }.unwrap();
        assert!(
            unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(owner.0, &mut cursor) }
                .as_bool()
        );
        set_anchor(
            menu.raw(),
            Some((
                cursor.x as f32 / scale - 8.0,
                cursor.y as f32 / scale - 8.0,
                32.0,
                32.0,
            )),
            false,
            true,
        )
        .unwrap();
        // HTNOWHERE avoids starting a native move/menu loop in this synthetic event.
        unsafe { SendMessageW(owner.0, message, Some(WPARAM(HTNOWHERE as usize)), None) };
        assert!(
            !unsafe { IsWindow(Some(menu.0)) }.as_bool(),
            "message {message}"
        );
    }
}

#[test]
fn completion_menu_receives_clicks_without_activating_or_stealing_focus() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), false).unwrap();
    apply_pending(menu.0);
    let keyboard = Keyboard::before([&owner, &menu]);
    assert_ne!(
        unsafe { GetWindowLongPtrW(menu.0, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0,
        0
    );
    assert_eq!(
        unsafe { SendMessageW(menu.0, WM_MOUSEACTIVATE, None, None) }.0,
        MA_NOACTIVATE as isize
    );
    assert_eq!(
        unsafe { SendMessageW(menu.0, WM_NCHITTEST, None, None) }.0,
        HTCLIENT as isize
    );
    set_anchor(menu.raw(), Some((200.0, 200.0, 40.0, 20.0)), false, false).unwrap();
    place(menu.raw(), Some((160.0, 100.0, 16.0)), 1.0).unwrap();
    apply_pending(menu.0);
    assert!(unsafe { IsWindowVisible(menu.0) }.as_bool());
    keyboard.assert_left_alone();
}

fn show_test_menu(menu: &TestWindow) {
    set_anchor(menu.raw(), Some((200.0, 200.0, 40.0, 20.0)), false, false).unwrap();
    place(menu.raw(), Some((160.0, 100.0, 16.0)), 1.0).unwrap();
    apply_pending(menu.0);
}

fn queued_recipient(owner: HWND, message: u32, value: usize) -> MSG {
    unsafe { PostMessageW(Some(owner), message, WPARAM(value), LPARAM(0x1234)) }.unwrap();
    let mut received = MSG::default();
    assert!(
        unsafe { PeekMessageW(&mut received, Some(owner), message, message, PM_REMOVE) }.as_bool()
    );
    assert_eq!(received.message, message);
    assert_eq!(received.wParam.0, value);
    assert_eq!(received.lParam.0, 0x1234);
    received
}

#[test]
fn interactive_menus_route_queued_keys_and_text_without_changing_native_focus() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    super::super::windows_window_owner::set_owner(menu.0, owner.0).unwrap();
    configure_menu(menu.raw(), owner.raw(), owner.raw(), true).unwrap();
    let keyboard = Keyboard::before([&owner, &menu]);
    // A configured but unpainted menu must not swallow the form's input.
    assert_eq!(queued_recipient(owner.0, WM_KEYDOWN, 0x28).hwnd, owner.0);
    show_test_menu(&menu);
    for (message, value) in [
        (WM_KEYDOWN, 0x28),
        (WM_KEYUP, 0x28), // arrows
        (WM_KEYDOWN, 0x0d),
        (WM_KEYDOWN, 0x1b), // Enter / Escape
        (WM_KEYDOWN, 0x09),
        (WM_KEYDOWN, 0x56), // Tab / paste key
        (WM_SYSKEYDOWN, 0x73),
        (WM_SYSKEYUP, 0x73), // Alt+F4
        (WM_CHAR, 'é' as usize),
        (WM_CHAR, 0xd83d),
        (WM_CHAR, 0xde00),
        (WM_DEADCHAR, '^' as usize),
    ] {
        let received = queued_recipient(owner.0, message, value);
        assert_eq!(received.hwnd, menu.0, "message {message}");
    }
    // Mouse and lifecycle messages must still reach the actual form.
    assert_eq!(queued_recipient(owner.0, WM_MOUSEMOVE, 0).hwnd, owner.0);
    assert_eq!(queued_recipient(owner.0, WM_CLOSE, 0).hwnd, owner.0);
    keyboard.assert_left_alone();
    assert_eq!(
        unsafe { SendMessageW(menu.0, WM_MOUSEACTIVATE, None, None) }.0,
        MA_NOACTIVATE as isize
    );
    keyboard.assert_left_alone();
}

#[test]
fn keyboard_returns_from_submenus_and_stays_with_each_form_or_completion_source() {
    let owner = TestWindow::new();
    let menu = TestWindow::new();
    let child = TestWindow::new();
    let completion = TestWindow::new();
    let other_owner = TestWindow::new();
    let other_menu = TestWindow::new();
    for (popup, parent, form, interactive) in [
        (&menu, &owner, &owner, true),
        (&child, &menu, &owner, true),
        (&completion, &child, &owner, false),
        (&other_menu, &other_owner, &other_owner, true),
    ] {
        super::super::windows_window_owner::set_owner(popup.0, parent.0).unwrap();
        configure_menu(popup.raw(), parent.raw(), form.raw(), interactive).unwrap();
        show_test_menu(popup);
    }
    // Completion keeps keyboard input in the editable field of the submenu.
    assert_eq!(queued_recipient(owner.0, WM_CHAR, 65).hwnd, child.0);
    assert_eq!(
        queued_recipient(other_owner.0, WM_KEYDOWN, 0x28).hwnd,
        other_menu.0
    );
    drop(completion);
    drop(child);
    assert_eq!(queued_recipient(owner.0, WM_KEYDOWN, 0x26).hwnd, menu.0);
    // Messages already addressed to a menu are never redirected recursively.
    assert_eq!(queued_recipient(menu.0, WM_KEYDOWN, 0x28).hwnd, menu.0);
    drop(menu);
    assert_eq!(queued_recipient(owner.0, WM_CHAR, 66).hwnd, owner.0);
    assert_eq!(
        queued_recipient(other_owner.0, WM_CHAR, 67).hwnd,
        other_menu.0
    );
    drop(other_menu);
    assert_eq!(
        queued_recipient(other_owner.0, WM_KEYDOWN, 0x28).hwnd,
        other_owner.0
    );
}
