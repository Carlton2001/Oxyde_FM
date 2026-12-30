//! Items written at the release only: nothing before it, nothing for Oxyde's own windows,
//! and the Shell copies what it is given.
use super::*;
use crate::platform::{PromisedFiles, PromisedOutcome};
use std::path::{Path, PathBuf};

/// A promise of `file`, which writing creates with its content, or fails to.
fn promised(file: &Path, fails: bool, writes: &Rc<Cell<u32>>) -> PromisedFiles {
    let (file, writes) = (file.to_path_buf(), writes.clone());
    PromisedFiles {
        members: vec![String::from(r"C:\archive.zip\note.txt")],
        write: Box::new(move |outcome: Rc<PromisedOutcome>| {
            writes.set(writes.get() + 1);
            if fails {
                outcome.finish(Vec::new());
            } else {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, b"member").unwrap();
                outcome.finish(vec![file.to_string_lossy().into_owned()]);
            }
        }),
    }
}

fn formats_of(path: &Path) -> data::Formats {
    Rc::new(RefCell::new(BTreeMap::from([(
        CF_HDROP.0,
        super::super::windows_clipboard_write::file_bytes(&[path.to_string_lossy().into_owned()]),
    )])))
}

fn owner() -> HWND {
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Oxyde promised drag test"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

/// What the drag loop is told at a release, the target having answered `effect`.
fn release(
    effect: DROPEFFECT,
    escape: bool,
    own: Option<FileDropEffect>,
    fails: bool,
) -> (HRESULT, u32) {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("staging").join("note.txt");
    let writes = Rc::new(Cell::new(0));
    let formats = formats_of(&file);
    let object: IDataObject = data::FileData {
        formats: formats.clone(),
    }
    .into();
    let (promise, _session) =
        promised::Promise::new(promised(&file, fails, &writes), &object, formats);
    promised::set_own_over(own);
    let owner = owner();
    let source: IDropSource = Source {
        feedback: Rc::new(RefCell::new(Box::new(|_: FileDragFeedback| {}))),
        owner,
        preview_dismissed: Cell::new(false),
        secondary: false,
        effect: Cell::new(DROPEFFECT_NONE),
        promised: Some(promise),
        writing: Cell::new(false),
    }
    .into();
    unsafe {
        let _ = source.GiveFeedback(effect);
        // Held, nothing is written, whatever the target reads meanwhile.
        assert_eq!(source.QueryContinueDrag(false, MK_LBUTTON), S_OK);
        assert_eq!(data::read_paths(&object).unwrap(), [file.to_str().unwrap()]);
    }
    assert!(!file.exists() && writes.get() == 0);
    let result = unsafe { source.QueryContinueDrag(escape, MODIFIERKEYS_FLAGS(0)) };
    assert_eq!(file.exists(), writes.get() == 1 && !fails);
    let _ = unsafe { DestroyWindow(owner) };
    (result, writes.get())
}

#[test]
fn files_are_written_only_at_a_release_that_takes_them() {
    let copy = DROPEFFECT_COPY;
    assert_eq!(release(copy, false, None, false), (DRAGDROP_S_DROP, 1));
    // Refused by the target, cancelled, or left on an Oxyde window.
    assert_eq!(
        release(DROPEFFECT_NONE, false, None, false),
        (DRAGDROP_S_DROP, 0)
    );
    assert_eq!(release(copy, true, None, false), (DRAGDROP_S_CANCEL, 0));
    let own = Some(FileDropEffect::Move);
    assert_eq!(release(copy, false, own, false), (DRAGDROP_S_DROP, 0));
    // A failure or a cancel of the writing: the target is given nothing.
    assert_eq!(release(copy, false, None, true), (DRAGDROP_S_CANCEL, 1));
}

use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_RETURN};

thread_local! {
    /// What the window of `keys_reach_a_window_while_the_files_are_written` was told.
    static KEYS: RefCell<Vec<(bool, usize)>> = const { RefCell::new(Vec::new()) };
    static OUTCOME: RefCell<Option<Rc<PromisedOutcome>>> = const { RefCell::new(None) };
}

/// As a GPUI window: it takes its key presses from a modal loop's own message.
unsafe extern "system" fn keyed(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let modal = unsafe { RegisterWindowMessageW(w!("Oxyde.GpuiModalKeyDown")) };
    if message == modal || message == WM_KEYDOWN {
        KEYS.with_borrow_mut(|keys| keys.push((message == modal, wparam.0)));
        return LRESULT(1);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn written(_: HWND, _: u32, timer: usize, _: u32) {
    let _ = unsafe { KillTimer(None, timer) };
    if let Some(outcome) = OUTCOME.take() {
        outcome.finish(vec![r"C:\staging\note.txt".into()]);
    }
}

#[test]
fn keys_reach_a_window_while_the_files_are_written() {
    let class = WNDCLASSW {
        lpfnWndProc: Some(keyed),
        lpszClassName: w!("Oxyde promised keys test"),
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    // The writing ends later, after the keys typed meanwhile, as in a password prompt.
    let files = PromisedFiles {
        members: Vec::new(),
        write: Box::new(move |outcome| {
            OUTCOME.set(Some(outcome));
            for key in [VK_BACK, VK_RETURN] {
                unsafe {
                    PostMessageW(Some(window), WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(0))
                }
                .unwrap();
            }
            unsafe { SetTimer(None, 0, 100, Some(written)) };
        }),
    };
    let formats = formats_of(Path::new(r"C:\staging\note.txt"));
    let object: IDataObject = data::FileData {
        formats: formats.clone(),
    }
    .into();
    let (promise, _session) = promised::Promise::new(files, &object, formats);
    assert!(promise.write(window));
    let _ = unsafe { DestroyWindow(window) };
    assert_eq!(
        KEYS.take(),
        [(true, VK_BACK.0 as usize), (true, VK_RETURN.0 as usize)]
    );
}

#[test]
fn members_are_known_to_their_own_session_only() {
    let file = PathBuf::from(r"C:\staging\note.txt");
    let writes = Rc::new(Cell::new(0));
    let (dragged, other): (IDataObject, IDataObject) = (
        data::FileData {
            formats: formats_of(&file),
        }
        .into(),
        data::FileData {
            formats: formats_of(&file),
        }
        .into(),
    );
    let session =
        promised::Promise::new(promised(&file, false, &writes), &dragged, formats_of(&file)).1;
    assert_eq!(
        promised::own_members(&dragged).unwrap(),
        [r"C:\archive.zip\note.txt"]
    );
    assert!(promised::own_members(&other).is_none());
    drop(session);
    assert!(promised::own_members(&dragged).is_none());
}

/// A real OLE drag on a desktop of its own, which shows nothing: the Shell's own drop
/// target of a folder, as an Explorer window has it, is given the files.
#[test]
#[ignore = "runs an OLE drag on a hidden desktop"]
fn the_shell_copies_the_files_written_at_the_release() {
    use windows::Win32::UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName};

    #[link(name = "user32")]
    extern "system" {
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *const u8,
            flags: u32,
            access: u32,
            security: *const u8,
        ) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
    }

    let name: Vec<u16> = "oxyde-drag-test\0".encode_utf16().collect();
    let desktop = unsafe {
        CreateDesktopW(
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0x1000_0000,
            std::ptr::null(),
        )
    };
    assert!(desktop != 0);
    std::thread::spawn(move || unsafe {
        assert!(SetThreadDesktop(desktop) != 0);
        OleInitialize(None).unwrap();
        for fails in [false, true] {
            // The release of the last drag may still be queued.
            let mut left = MSG::default();
            while PeekMessageW(&mut left, None, 0, 0, PM_REMOVE).as_bool() {}
            let root = tempfile::tempdir().unwrap();
            let file = root.path().join("staging").join("note.txt");
            let received = root.path().join("received");
            std::fs::create_dir(&received).unwrap();
            let folder = crate::utils::path_text::hstring(&received).unwrap();
            let item: IShellItem = SHCreateItemFromParsingName(&folder, None).unwrap();
            let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
            // A STATIC window lets the pointer through: an EDIT takes it.
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!("target"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                2000,
                2000,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            RegisterDragDrop(window, &target).unwrap();
            let writes = Rc::new(Cell::new(0));
            let thread = windows::Win32::System::Threading::GetCurrentThreadId();
            let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let poster = std::thread::spawn({
                let done = done.clone();
                move || {
                    for step in 0..200 {
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        if done.load(std::sync::atomic::Ordering::SeqCst) {
                            break;
                        }
                        // Moves with the button, then its release.
                        let (message, keys) = if step < 6 {
                            (WM_MOUSEMOVE, 1)
                        } else {
                            (WM_LBUTTONUP, 0)
                        };
                        // Posted to the thread: the drag loop reads its queue, and a
                        // thread of another desktop cannot name its capture window.
                        let at = LPARAM(100 | (100 << 16));
                        let _ = PostThreadMessageW(thread, message, WPARAM(keys), at);
                    }
                }
            });
            let result = session(
                window,
                Pending {
                    paths: vec![file.to_string_lossy().into_owned()],
                    items: FileDragItems::default(),
                    secondary: false,
                    promised: Some(promised(&file, fails, &writes)),
                    feedback: Rc::new(RefCell::new(Box::new(|_: FileDragFeedback| {}))),
                },
            );
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            poster.join().unwrap();
            // The Shell may copy on a thread of its own.
            let copy = received.join("note.txt");
            let mut message = MSG::default();
            for _ in 0..100 {
                if copy.exists() || fails {
                    break;
                }
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert_eq!(writes.get(), 1);
            assert_eq!(result.cancelled, fails);
            assert!(!result.delete_sources);
            if fails {
                assert!(!copy.exists());
            } else {
                assert_eq!(std::fs::read(&copy).unwrap(), b"member");
                // Copied, never moved.
                assert!(file.exists());
                assert_eq!(result.effect, FileDropEffect::Copy);
            }
            RevokeDragDrop(window).unwrap();
            let _ = DestroyWindow(window);
        }
    })
    .join()
    .unwrap();
}
