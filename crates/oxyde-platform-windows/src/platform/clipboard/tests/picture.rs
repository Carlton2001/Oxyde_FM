//! Reads a real clipboard, but one of a window station of the test's own: the user's is
//! neither read nor changed. A process has one window station, so that the test runs
//! again in a process of its own.
use super::super::{get_clipboard_files, set_clipboard_files, ATTEMPTS, PAUSE};
use super::*;
use crate::platform::{windows_clipboard_write as write, windows_dib};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowStationW(
        name: *const u16,
        flags: u32,
        access: u32,
        security: *const u8,
    ) -> isize;
    fn SetProcessWindowStation(station: isize) -> i32;
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const u8,
        flags: u32,
        access: u32,
        security: *const u8,
    ) -> isize;
    fn SetThreadDesktop(desktop: isize) -> i32;
    fn GetProcessWindowStation() -> isize;
    fn GetUserObjectInformationW(
        object: isize,
        index: i32,
        information: *mut u16,
        length: u32,
        needed: *mut u32,
    ) -> i32;
}

const ALONE: &str = "OXYDE_TEST_OWN_CLIPBOARD";
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const LIMIT: usize = 1 << 20;

/// Until the process ends.
fn leave_the_users_clipboard() {
    unsafe {
        let none = std::ptr::null;
        let station = CreateWindowStationW(none(), 0, MAXIMUM_ALLOWED, std::ptr::null());
        assert_ne!(station, 0, "{}", Error::last_os_error());
        assert_ne!(SetProcessWindowStation(station), 0);
        let name = windows::core::w!("Default").as_ptr();
        let desktop = CreateDesktopW(
            name,
            none(),
            std::ptr::null(),
            0,
            MAXIMUM_ALLOWED,
            std::ptr::null(),
        );
        assert_ne!(desktop, 0, "{}", Error::last_os_error());
        assert_ne!(SetThreadDesktop(desktop), 0);
        // The user's session has the station named WinSta0.
        let (mut name, mut length) = ([0; 64], 0);
        let station = GetProcessWindowStation();
        let told = GetUserObjectInformationW(station, 2, name.as_mut_ptr(), 128, &mut length);
        assert_ne!(told, 0);
        assert!(!String::from_utf16_lossy(&name).starts_with("WinSta0"));
    }
}

/// Another application's copy, its formats in this order.
fn put(formats: &[(u32, &[u8])]) {
    unsafe {
        OpenClipboard(None).unwrap();
        EmptyClipboard().unwrap();
        for (format, bytes) in formats {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            let data = GlobalLock(memory).cast::<u8>();
            data.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(*format, Some(HANDLE(memory.0))).unwrap();
        }
        CloseClipboard().unwrap();
    }
}

fn png() -> Option<Vec<u8>> {
    match read(LIMIT).unwrap() {
        Some(ClipboardPicture::Png(bytes)) => Some(bytes),
        _ => None,
    }
}

fn bitmap() -> Option<Vec<u8>> {
    match read(LIMIT).unwrap() {
        Some(ClipboardPicture::Bitmap(bytes)) => Some(bytes),
        _ => None,
    }
}

fn nothing() -> bool {
    !available() && read(LIMIT).unwrap().is_none()
}

#[test]
fn an_image_is_read_from_the_clipboard_only_when_it_comes_alone() {
    if std::env::var_os(ALONE).is_none() {
        let name = std::thread::current().name().unwrap().to_owned();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let told = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && told.contains("1 passed"),
            "{told}"
        );
        return;
    }
    leave_the_users_clipboard();
    let dib = windows_dib::opaque(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    let (text, dib_format) = (u32::from(CF_UNICODETEXT.0), u32::from(CF_DIB.0));
    let mime = registered_format(PNG[1]).unwrap();
    // Another run may have left something: the station is that of the logon session.
    put(&[]);
    assert!(nothing());

    // Oxyde's own Copy image.
    write::set_image(b"the PNG", &dib).unwrap();
    assert!(available());
    assert_eq!(png().unwrap(), b"the PNG");
    put(&[(mime, b"named by its type")]);
    assert_eq!(png().unwrap(), b"named by its type");

    // Print Screen: a bitmap alone.
    put(&[(dib_format, &dib)]);
    assert!(available());
    assert_eq!(bitmap().unwrap(), dib);
    // The owner's own, with its transparency, not the one Windows makes of it.
    let mut fifth = vec![0; 124 + 8];
    fifth[0] = 124;
    fifth[4] = 2;
    fifth[8] = 1;
    fifth[12] = 1;
    fifth[14] = 32;
    put(&[(CF_DIBV5.0.into(), &fifth)]);
    assert!(available());
    assert_eq!(bitmap().unwrap(), fifth);

    let long = vec![7; LIMIT + 1];
    put(&[(mime, &long)]);
    let error = read(LIMIT).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::FileTooLarge);
    put(&[(mime, &long), (dib_format, &dib)]);
    assert_eq!(bitmap().unwrap(), dib);

    // Cells of a spreadsheet, files, and text alone.
    put(&[(text, b"a\0\0\0"), (dib_format, &dib)]);
    assert!(nothing());
    put(&[(1, b"ANSI\0"), (mime, b"a picture of it")]);
    assert!(nothing());
    write::set_files(&[r"C:\Windows\win.ini".into()], false).unwrap();
    assert!(nothing());
    write::set_text("text").unwrap();
    assert!(nothing());

    // Two pastes at once do not close the clipboard under each other.
    put(&[(dib_format, &dib)]);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..200).for_each(|_| assert_eq!(bitmap().unwrap(), dib)));
        }
    });

    // Another application keeps it open for a moment.
    let holder = hold(PAUSE * 3);
    assert!(ClipboardReadSession::open().is_err());
    assert_eq!(bitmap().unwrap(), dib);
    holder.join().unwrap();

    files_are_awaited_and_never_named_for_another();
}

/// On the clipboard of the test above, which one process at a time may use.
fn files_are_awaited_and_never_named_for_another() {
    let files = vec![r"C:\Windows\win.ini".to_owned()];
    set_clipboard_files(files.clone(), true).unwrap();
    let holder = hold(PAUSE * 3);
    assert_eq!(get_clipboard_files().unwrap(), (files.clone(), true));
    holder.join().unwrap();

    let holder = hold(PAUSE * (ATTEMPTS + 10));
    let error = get_clipboard_files().unwrap_err().to_string();
    assert!(
        error.contains(crate::models::error::CLIPBOARD_BUSY),
        "{error}"
    );
    holder.join().unwrap();

    let twin = vec![files[0].clone(), r"C:\Windows\win.ini.".to_owned()];
    let error = set_clipboard_files(twin, false).unwrap_err().to_string();
    assert!(
        error.contains(crate::models::error::SHELL_NAME_UNADDRESSABLE),
        "{error}"
    );
    assert_eq!(get_clipboard_files().unwrap(), (files, true));

    // Without files, nothing is awaited.
    write::set_text("text").unwrap();
    let holder = hold(PAUSE * 3);
    assert_eq!(get_clipboard_files().unwrap(), (Vec::new(), false));
    holder.join().unwrap();
}

/// Another application keeping the clipboard open, already so on return.
fn hold(time: std::time::Duration) -> std::thread::JoinHandle<()> {
    let (opened, wait) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || unsafe {
        let window = CreateWindowExW(
            Default::default(),
            windows::core::w!("STATIC"),
            None,
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        );
        let window = window.unwrap();
        OpenClipboard(Some(window)).unwrap();
        opened.send(()).unwrap();
        std::thread::sleep(time);
        CloseClipboard().unwrap();
        DestroyWindow(window).unwrap();
    });
    wait.recv().unwrap();
    holder
}
