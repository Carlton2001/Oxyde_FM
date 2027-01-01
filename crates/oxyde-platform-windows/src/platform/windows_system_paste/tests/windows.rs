use super::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, WS_POPUP,
};

/// Hidden, behind the windows of this class other programs may have.
#[test]
fn a_window_of_this_process_is_found_behind_those_of_others() {
    let class = w!("tooltips_class32");
    unsafe {
        let window = CreateWindowExW(
            Default::default(),
            class,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let behind = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, behind).unwrap();
        assert!(own_window(class));
        DestroyWindow(window).unwrap();
    }
    assert!(!own_window(w!("OxydeNoWindowHasThisClass")));
}

#[test]
fn a_phone_is_never_handed_to_the_shell() {
    let phone = "mtp://Phone/Storage/Download";
    let refused = crate::models::error::PASTE_UNREADABLE_FOR_PHONE;
    assert_eq!(has_work(phone, true), Err(refused.to_string()));
    assert_eq!(has_work(phone, false), Ok(false));
    assert_eq!(has_work("C:\\Folder", true), Ok(true));
    assert_eq!(has_work("C:\\Folder", false), Ok(false));
}

#[test]
fn a_message_ends_the_wait_between_two_looks() {
    use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
    unsafe {
        let thread = windows::Win32::System::Threading::GetCurrentThreadId();
        let mut message = MSG::default();
        // Gives this thread its message queue.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_REMOVE);
        PostThreadMessageW(thread, WM_APP, Default::default(), Default::default()).unwrap();
        pump_messages(Duration::from_millis(1));
        assert!(!PeekMessageW(&mut message, None, WM_APP, WM_APP, PM_REMOVE).as_bool());
    }
}
