//! A whole-disk reset needs an administrator: Oxyde starts itself elevated with
//! `--format-disk`, Windows asking the user first. The request travels on the command
//! line, which the elevation prompt shows, so nothing can be slipped in after the user
//! agreed; progress and log lines come back on a named pipe, Cancel goes on another.
use crate::commands::volume_format::{FormatFailure, FormatProgress, FormatRequest, FormatStage};
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, ERROR_CANCELLED, HANDLE, HLOCAL, HWND};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const FLAG: &str = "--format-disk";
const PIPE_PREFIX: &str = r"\\.\pipe\oxyde-format-";
const DONE_OK: &str = "ok";
/// The elevated Oxyde connects at once once started; the prompt may wait for the user.
const STILL_ACTIVE: u32 = 259;

// Parent side.

/// Resets the disk of `request` in an elevated Oxyde and follows it.
pub(super) fn reset_disk(
    request: &FormatRequest,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    let id = format!("{:032x}", random());
    let out = Pipe::create(&format!("{PIPE_PREFIX}{id}-out"), true)?;
    let back = Pipe::create(&format!("{PIPE_PREFIX}{id}-in"), false)?;
    let json =
        serde_json::to_vec(request).map_err(|error| FormatFailure::Other(error.to_string()))?;
    let process = launch(&id, &hex(&json), request.owner)?;
    connect(&out, &back, &process)?;
    let finished = AtomicBool::new(false);
    let mut back = back.into_file();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !finished.load(Ordering::SeqCst) {
                if progress.cancelled() {
                    let _ = back.write_all(b"C\n");
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let result = follow(out.into_file(), progress);
        finished.store(true, Ordering::SeqCst);
        result
    });
    process.wait(Duration::from_secs(10));
    result
}

/// Reads progress, log and the outcome until the elevated Oxyde is done.
fn follow(out: std::fs::File, progress: &dyn FormatProgress) -> Result<(), FormatFailure> {
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else {
            break;
        };
        let (kind, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        match kind {
            "P" => {
                let mut fields = rest.split(' ');
                let stage = fields.next().and_then(stage_from);
                let done = fields.next().and_then(|value| value.parse().ok());
                let total = fields.next().and_then(|value| value.parse().ok());
                if let (Some(stage), Some(done), Some(total)) = (stage, done, total) {
                    progress.report(stage, done, total);
                }
            }
            "L" => log::info!("Disk reset: {rest}"),
            "W" => log::warn!("Disk reset: {rest}"),
            "D" if rest == DONE_OK => return Ok(()),
            "D" => {
                return Err(FormatFailure::from_message(rest).map_or_else(
                    || FormatFailure::Other(rest.to_string()),
                    |(failure, _)| failure,
                ))
            }
            _ => {}
        }
    }
    Err(FormatFailure::Other(
        "The elevated Oxyde stopped before the end".into(),
    ))
}

fn stage_name(stage: FormatStage) -> &'static str {
    match stage {
        FormatStage::Preparing => "preparing",
        FormatStage::Verifying => "verifying",
        FormatStage::Formatting => "formatting",
        FormatStage::Finishing => "finishing",
    }
}

fn stage_from(name: &str) -> Option<FormatStage> {
    [
        FormatStage::Preparing,
        FormatStage::Verifying,
        FormatStage::Formatting,
        FormatStage::Finishing,
    ]
    .into_iter()
    .find(|stage| stage_name(*stage) == name)
}

/// Starts this executable elevated. A declined prompt is a cancellation.
fn launch(id: &str, request: &str, owner: Option<u64>) -> Result<Process, FormatFailure> {
    let executable =
        std::env::current_exe().map_err(|error| FormatFailure::Other(error.to_string()))?;
    let file = HSTRING::from(executable.as_os_str());
    let parameters = HSTRING::from(format!("{FLAG} {id} {request}"));
    let verb = HSTRING::from("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: HWND(owner.unwrap_or_default() as *mut std::ffi::c_void),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the process handle is owned below.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) if !info.hProcess.is_invalid() => Ok(Process(info.hProcess)),
        Ok(()) => Err(FormatFailure::Other("No elevated process".into())),
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => {
            log::info!("The elevation to reset a disk was declined");
            Err(FormatFailure::Cancelled)
        }
        Err(error) => Err(FormatFailure::Other(error.message())),
    }
}

/// Waits for the elevated Oxyde to open both pipes, or to end without doing so.
fn connect(out: &Pipe, back: &Pipe, process: &Process) -> Result<(), FormatFailure> {
    let (sender, receiver) = std::sync::mpsc::channel();
    // Handle values: the pipes stay open for as long as this scope.
    let handles = [out.0 .0 as usize, back.0 .0 as usize];
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let connected = handles.into_iter().all(|handle| {
                // SAFETY: an open pipe of this process, as above.
                let result = unsafe { ConnectNamedPipe(HANDLE(handle as *mut _), None) };
                result.is_ok()
                    || result.is_err_and(|error| {
                        error.code()
                            == windows::Win32::Foundation::ERROR_PIPE_CONNECTED.to_hresult()
                    })
            });
            let _ = sender.send(connected);
        });
        loop {
            match receiver.recv_timeout(Duration::from_millis(200)) {
                Ok(true) => return Ok(()),
                Ok(false) => {
                    return Err(FormatFailure::Other(
                        "The elevated Oxyde did not connect".into(),
                    ))
                }
                Err(_) if !process.running() => {
                    // Connecting to the pipes ends the wait on them.
                    let _ = std::fs::OpenOptions::new().read(true).open(&out.1);
                    let _ = std::fs::OpenOptions::new().write(true).open(&back.1);
                    return Err(FormatFailure::Other(format!(
                        "The elevated Oxyde ended with code {}",
                        process.exit_code()
                    )));
                }
                Err(_) => {}
            }
        }
    })
}

struct Process(HANDLE);

impl Process {
    fn running(&self) -> bool {
        self.exit_code() == STILL_ACTIVE
    }

    fn exit_code(&self) -> u32 {
        let mut code = 0u32;
        // SAFETY: an open process handle and an output integer.
        let _ = unsafe { GetExitCodeProcess(self.0, &mut code) };
        code
    }

    fn wait(&self, limit: Duration) {
        // SAFETY: an open process handle.
        let _ = unsafe { WaitForSingleObject(self.0, limit.as_millis() as u32) };
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: opened by `ShellExecuteExW`, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A pipe of this process, its name kept to unblock a wait on it.
struct Pipe(HANDLE, String);

impl Pipe {
    /// `inbound`: the elevated Oxyde writes, this one reads.
    fn create(name: &str, inbound: bool) -> Result<Self, FormatFailure> {
        // The user and administrators, who may be another account, at medium integrity.
        let sddl = HSTRING::from("D:(A;;GRGW;;;OW)(A;;GRGW;;;BA)(A;;GA;;;SY)S:(ML;;NW;;;ME)");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a terminated string; the descriptor is freed below.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|error| FormatFailure::Other(error.message()))?;
        let security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let direction = if inbound {
            PIPE_ACCESS_INBOUND
        } else {
            PIPE_ACCESS_OUTBOUND
        };
        // SAFETY: a terminated name and attributes living through the call.
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(name),
                direction | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
                0,
                Some(&security),
            )
        };
        // SAFETY: allocated by the conversion above, freed once.
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        if handle.is_invalid() {
            return Err(FormatFailure::Other(
                windows::core::Error::from_thread().message(),
            ));
        }
        Ok(Self(handle, name.to_string()))
    }

    fn into_file(self) -> std::fs::File {
        use std::os::windows::io::FromRawHandle;
        let handle = self.0;
        std::mem::forget(self);
        // SAFETY: the handle is owned by this pipe, handed over to the file.
        unsafe { std::fs::File::from_raw_handle(handle.0) }
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: created by `create`, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn random() -> u128 {
    // SAFETY: no arguments.
    unsafe { windows::Win32::System::Com::CoCreateGuid() }
        .map(|guid| guid.to_u128())
        .unwrap_or_else(|_| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(text.get(index..index + 2)?, 16).ok())
        .collect()
}

// Elevated side.

/// Runs the reset when this process is the elevated Oxyde; whether it was.
pub(super) fn run_if_requested() -> bool {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).map(String::as_str) != Some(FLAG) {
        return false;
    }
    let (Some(id), Some(request)) = (arguments.get(2), arguments.get(3)) else {
        return true;
    };
    // Only a pipe name of Oxyde's own: hexadecimal digits.
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return true;
    }
    let Some(request) =
        unhex(request).and_then(|json| serde_json::from_slice::<FormatRequest>(&json).ok())
    else {
        return true;
    };
    let Ok(out) = std::fs::OpenOptions::new()
        .write(true)
        .open(format!("{PIPE_PREFIX}{id}-out"))
    else {
        return true;
    };
    let Ok(back) = std::fs::OpenOptions::new()
        .read(true)
        .open(format!("{PIPE_PREFIX}{id}-in"))
    else {
        return true;
    };
    let out = Arc::new(Mutex::new(out));
    let _ = log::set_boxed_logger(Box::new(Forward(out.clone())));
    log::set_max_level(log::LevelFilter::Info);
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let cancelled = cancelled.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(back).lines() {
                match line.as_deref() {
                    Ok("C") => cancelled.store(true, Ordering::SeqCst),
                    Ok(_) => {}
                    Err(_) => return,
                }
            }
        });
    }
    let progress = Forwarded {
        out: out.clone(),
        cancelled,
    };
    let outcome = match super::disk::reset(&request, &progress) {
        Ok(()) => DONE_OK.to_string(),
        Err(failure) => failure.to_string(),
    };
    let _ = writeln!(out.lock().unwrap(), "D {}", outcome.replace('\n', " "));
    true
}

/// Progress sent to the Oxyde that asked, and its Cancel received.
struct Forwarded {
    out: Arc<Mutex<std::fs::File>>,
    cancelled: Arc<AtomicBool>,
}

impl FormatProgress for Forwarded {
    fn report(&self, stage: FormatStage, done: u64, total: u64) {
        let _ = writeln!(
            self.out.lock().unwrap(),
            "P {} {done} {total}",
            stage_name(stage)
        );
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// The elevated Oxyde's log, written by the Oxyde that asked.
struct Forward(Arc<Mutex<std::fs::File>>);

impl log::Log for Forward {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let kind = if record.level() <= log::Level::Warn {
            "W"
        } else {
            "L"
        };
        let text = record.args().to_string().replace('\n', " ");
        let _ = writeln!(self.0.lock().unwrap(), "{kind} {text}");
    }

    fn flush(&self) {}
}

#[cfg(test)]
#[path = "tests/elevated.rs"]
mod tests;
