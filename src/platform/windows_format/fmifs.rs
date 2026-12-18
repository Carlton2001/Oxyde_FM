//! `FormatEx` of `fmifs.dll`, the formatter behind Explorer's dialog and `format.com`.
//! It is not documented but has kept its signature since Windows 2000; its callback
//! reports progress and failures by command numbers, as ReactOS and Rufus list them.
use crate::commands::volume_format::{FormatFailure, FormatProgress, FormatStage};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{s, w, BOOL, PCWSTR};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

type Callback = unsafe extern "system" fn(command: i32, action: u32, data: *mut c_void) -> u8;
type FormatEx = unsafe extern "system" fn(
    root: PCWSTR,
    media: i32,
    file_system: PCWSTR,
    label: PCWSTR,
    quick: BOOL,
    cluster_bytes: u32,
    callback: Callback,
);

const PROGRESS: i32 = 0;
const ACCESS_DENIED: i32 = 6;
const WRITE_PROTECTED: i32 = 7;
const VOLUME_IN_USE: i32 = 8;
const DONE: i32 = 11;
const BAD_LABEL: i32 = 12;
const OUTPUT: i32 = 14;
const STRUCTURE_PROGRESS: i32 = 15;
const CLUSTER_SIZE_TOO_SMALL: i32 = 16;
const CLUSTER_SIZE_TOO_BIG: i32 = 17;
const VOLUME_TOO_SMALL: i32 = 18;
const VOLUME_TOO_BIG: i32 = 19;
const NO_MEDIA_IN_DRIVE: i32 = 20;
const DEVICE_NOT_READY: i32 = 24;

/// `TEXTOUTPUT`, a message the formatter would print.
#[repr(C)]
struct TextOutput {
    _lines: u32,
    output: *const i8,
}

/// The format running in this process: the callback carries no context of its own.
struct Session<'a> {
    progress: &'a dyn FormatProgress,
    failure: Mutex<Option<FormatFailure>>,
    done: Mutex<Option<bool>>,
}

static SESSION: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// One `FormatEx` at a time, the session being global.
static RUNNING: Mutex<()> = Mutex::new(());

fn format_ex() -> Option<FormatEx> {
    static FUNCTION: OnceLock<Option<FormatEx>> = OnceLock::new();
    *FUNCTION.get_or_init(|| {
        // SAFETY: a system library, kept loaded for the cached function pointer.
        unsafe {
            let library =
                LoadLibraryExW(w!("fmifs.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let function = GetProcAddress(library, s!("FormatEx"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                FormatEx,
            >(function))
        }
    })
}

/// Formats the volume at `root` (`F:\`), blocking until `FormatEx` returns.
pub(super) fn format(
    root: &str,
    media: i32,
    file_system: &str,
    label: &str,
    quick: bool,
    cluster_bytes: u32,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    let function =
        format_ex().ok_or_else(|| FormatFailure::Other("fmifs.dll has no FormatEx".into()))?;
    let _running = RUNNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let session = Session {
        progress,
        failure: Mutex::new(None),
        done: Mutex::new(None),
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (root, file_system, label) = (wide(root), wide(file_system), wide(label));
    SESSION.store(
        (&session as *const Session<'_>).cast_mut().cast(),
        Ordering::SeqCst,
    );
    // SAFETY: terminated strings that outlive the call; the callback reads the session
    // only during it, and the session is cleared before it goes out of scope.
    unsafe {
        function(
            PCWSTR(root.as_ptr()),
            media,
            PCWSTR(file_system.as_ptr()),
            PCWSTR(label.as_ptr()),
            BOOL::from(quick),
            cluster_bytes,
            callback,
        )
    };
    SESSION.store(std::ptr::null_mut(), Ordering::SeqCst);
    let failure = session.failure.lock().unwrap().take();
    let done = *session.done.lock().unwrap();
    match (done, failure) {
        // A refused name leaves the volume formatted without one.
        (Some(true), Some(failure)) => {
            log::warn!("FormatEx completed after reporting {failure:?}");
            Ok(())
        }
        (Some(true), None) => Ok(()),
        (_, Some(failure)) => Err(failure),
        _ if progress.cancelled() => Err(FormatFailure::Cancelled),
        _ => Err(FormatFailure::Other("FormatEx did not complete".into())),
    }
}

unsafe extern "system" fn callback(command: i32, _action: u32, data: *mut c_void) -> u8 {
    let session = SESSION.load(Ordering::SeqCst);
    if session.is_null() {
        return 1;
    }
    // SAFETY: `format` keeps the session alive while `FormatEx`, which calls this, runs.
    let session = unsafe { &*session.cast::<Session<'_>>() };
    let fail = |failure: FormatFailure| {
        session.failure.lock().unwrap().get_or_insert(failure);
    };
    match command {
        PROGRESS if !data.is_null() => {
            // SAFETY: the percentage done, a DWORD.
            let percent = unsafe { *data.cast::<u32>() };
            session
                .progress
                .report(FormatStage::Formatting, u64::from(percent.min(100)), 100);
        }
        DONE if !data.is_null() => {
            // SAFETY: whether the format succeeded, a BOOLEAN.
            let succeeded = unsafe { *data.cast::<u8>() } != 0;
            *session.done.lock().unwrap() = Some(succeeded);
        }
        ACCESS_DENIED => fail(FormatFailure::AccessDenied),
        WRITE_PROTECTED => fail(FormatFailure::WriteProtected),
        VOLUME_IN_USE => fail(FormatFailure::Busy(Vec::new())),
        BAD_LABEL => fail(FormatFailure::Label),
        CLUSTER_SIZE_TOO_SMALL | CLUSTER_SIZE_TOO_BIG | VOLUME_TOO_SMALL | VOLUME_TOO_BIG => {
            fail(FormatFailure::Size)
        }
        NO_MEDIA_IN_DRIVE | DEVICE_NOT_READY => fail(FormatFailure::NoMedia),
        OUTPUT if !data.is_null() => {
            // SAFETY: TEXTOUTPUT, a line count then an ANSI text.
            let text = unsafe { (*data.cast::<TextOutput>()).output };
            if !text.is_null() {
                // SAFETY: a terminated string the formatter owns during the call.
                let line = unsafe { std::ffi::CStr::from_ptr(text) };
                log::debug!("FormatEx: {}", line.to_string_lossy().trim_end());
            }
        }
        STRUCTURE_PROGRESS => {}
        other => log::debug!("FormatEx callback {other}"),
    }
    // Returning false stops the format: the volume is left unformatted.
    u8::from(!session.progress.cancelled())
}
