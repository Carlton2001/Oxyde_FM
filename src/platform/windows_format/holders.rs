//! The programs whose open files keep a volume from being locked. Windows names no one:
//! the system handle table is read, and each file handle of the processes Oxyde may look
//! into is copied to ask where it points.
use super::device::Device;
use super::volume::VolumeName;
use crate::commands::volume_format::VolumeUsers;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;
use std::time::Duration;
use windows::core::{s, w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::Storage::FileSystem::{
    GetFileType, GetFinalPathNameByHandleW, QueryDosDeviceW, FILE_NAME_OPENED, FILE_TYPE_DISK,
    GETFINALPATHNAMEBYHANDLE_FLAGS, VOLUME_NAME_NT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_DUP_HANDLE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const MAX_TABLE: usize = 256 * 1024 * 1024;
/// A handle opened for synchronous I/O answers once its pending call returns, which may
/// be never: the question is abandoned past this delay.
const NAME_TIMEOUT: Duration = Duration::from_millis(150);

type QuerySystemInformation = unsafe extern "system" fn(u32, *mut u8, u32, *mut u32) -> i32;

/// `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    object: usize,
    process: usize,
    handle: usize,
    access: u32,
    back_trace: u16,
    kind: u16,
    attributes: u32,
    reserved: u32,
}

/// Who holds the volume `name`, Oxyde left out.
pub(super) fn users(name: &VolumeName) -> VolumeUsers {
    match find(name) {
        Ok(users) => users,
        Err(error) => {
            log::warn!("Cannot list the programs using {name}: {error}");
            VolumeUsers {
                programs: Vec::new(),
                unidentified: true,
            }
        }
    }
}

fn find(name: &VolumeName) -> windows::core::Result<VolumeUsers> {
    let device = nt_device(name)?;
    // A handle of Oxyde's own tells which type index files have in the table.
    let marker = Device::open(&name.device(), 0)?;
    let own = std::process::id() as usize;
    let table = handles()?;
    let file_kind = table
        .iter()
        .find(|entry| entry.process == own && entry.handle == marker.handle().0 as usize)
        .map(|entry| entry.kind)
        .ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_UNEXPECTED)
        })?;
    let mut by_process: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for entry in &table {
        // 0 is idle and 4 the kernel: no program to close there.
        if entry.kind == file_kind
            && entry.process > 4
            && !(entry.process == own && entry.handle == marker.handle().0 as usize)
        {
            by_process
                .entry(entry.process)
                .or_default()
                .push(entry.handle);
        }
    }
    let mut own_holds = false;
    let mut namer = Namer::new();
    let mut programs = BTreeSet::new();
    // SAFETY: the pseudo handle of this process needs no closing.
    let current = unsafe { GetCurrentProcess() };
    for (process, handles) in by_process {
        // SAFETY: plain access rights; the handle is closed below.
        let Ok(source) = (unsafe {
            OpenProcess(
                PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                process as u32,
            )
        }) else {
            continue;
        };
        let holds = handles.into_iter().any(|handle| {
            let mut copy = HANDLE::default();
            // SAFETY: a handle value of `source`, copied into this process.
            let copied = unsafe {
                windows::Win32::Foundation::DuplicateHandle(
                    source,
                    HANDLE(handle as *mut _),
                    current,
                    &mut copy,
                    0,
                    false,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            copied.is_ok() && namer.on_volume(copy, &device)
        });
        if holds && process == own {
            own_holds = true;
        } else if holds {
            programs.insert(image_name(source).unwrap_or_else(|| format!("PID {process}")));
        }
        // SAFETY: opened above, closed once.
        let _ = unsafe { CloseHandle(source) };
    }
    drop(marker);
    // Oxyde's watches go with the dismount; a lock refused for nothing else seen is a
    // process Oxyde could not open.
    Ok(VolumeUsers {
        unidentified: programs.is_empty() && !own_holds,
        programs: programs.into_iter().collect(),
    })
}

/// `\Device\HarddiskVolume12` for `F:` or `Volume{…}`.
fn nt_device(name: &VolumeName) -> windows::core::Result<String> {
    let name: Vec<u16> = name.dos().encode_utf16().chain([0]).collect();
    let mut target = [0u16; 1024];
    // SAFETY: a terminated name and a buffer whose length bounds the copy.
    let length = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) } as usize;
    if length == 0 {
        return Err(windows::core::Error::from_thread());
    }
    let end = target.iter().position(|unit| *unit == 0).unwrap_or(length);
    Ok(String::from_utf16_lossy(&target[..end]))
}

/// The system's handle table, all processes together.
fn handles() -> windows::core::Result<Vec<Entry>> {
    // SAFETY: ntdll is loaded in every process; the function has this signature.
    let query: QuerySystemInformation = unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll"))?;
        let address = GetProcAddress(ntdll, s!("NtQuerySystemInformation"))
            .ok_or_else(windows::core::Error::from_thread)?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, QuerySystemInformation>(address)
    };
    let mut capacity = 4 * 1024 * 1024;
    loop {
        // u64 elements keep the table aligned for its pointer-sized fields.
        let mut buffer = vec![0u64; capacity / 8];
        let mut needed = 0u32;
        // SAFETY: the buffer is `capacity` bytes long and lives through the call.
        let status = unsafe {
            query(
                SYSTEM_EXTENDED_HANDLE_INFORMATION,
                buffer.as_mut_ptr().cast(),
                capacity as u32,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH && capacity < MAX_TABLE {
            capacity = (capacity * 2).max(needed as usize + 64 * 1024);
            continue;
        }
        if status < 0 {
            return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                status | 0x1000_0000,
            )));
        }
        let header = 2 * std::mem::size_of::<usize>();
        // SAFETY: the table starts with its entry count.
        let count = unsafe { *buffer.as_ptr().cast::<usize>() };
        let room = (capacity - header) / std::mem::size_of::<Entry>();
        // SAFETY: the system wrote `count` entries after the two-word header.
        let entries = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<u8>().add(header).cast::<Entry>(),
                count.min(room),
            )
        };
        return Ok(entries.to_vec());
    }
}

fn image_name(process: HANDLE) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the buffer's length is passed and updated by the call.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let path = String::from_utf16_lossy(&path[..length as usize]);
    path.rsplit('\\').next().map(str::to_string)
}

/// Asks where copied handles point from a thread of its own, given up when it hangs.
struct Namer {
    asks: Option<mpsc::Sender<usize>>,
    answers: Option<mpsc::Receiver<Option<String>>>,
}

impl Namer {
    fn new() -> Self {
        Self {
            asks: None,
            answers: None,
        }
    }

    /// Whether `copy` points into `device`; the copy is closed.
    fn on_volume(&mut self, copy: HANDLE, device: &str) -> bool {
        // SAFETY: a handle owned by this process.
        if unsafe { GetFileType(copy) } != FILE_TYPE_DISK {
            // SAFETY: copied for this question, closed once.
            let _ = unsafe { CloseHandle(copy) };
            return false;
        }
        if self.asks.is_none() {
            let (asks, questions) = mpsc::channel::<usize>();
            let (replies, answers) = mpsc::channel();
            std::thread::spawn(move || {
                for handle in questions {
                    let handle = HANDLE(handle as *mut _);
                    let _ = replies.send(final_path(handle));
                    // SAFETY: handed over by `on_volume`, closed once.
                    let _ = unsafe { CloseHandle(handle) };
                }
            });
            self.asks = Some(asks);
            self.answers = Some(answers);
        }
        let sent = self
            .asks
            .as_ref()
            .is_some_and(|asks| asks.send(copy.0 as usize).is_ok());
        let answer = sent
            .then(|| self.answers.as_ref()?.recv_timeout(NAME_TIMEOUT).ok())
            .flatten();
        let Some(answer) = answer else {
            // The thread is stuck on this handle and keeps it: a new one asks the rest.
            self.asks = None;
            self.answers = None;
            return false;
        };
        answer.is_some_and(|path| within(&path, device))
    }
}

fn final_path(handle: HANDLE) -> Option<String> {
    let mut path = vec![0u16; 1024];
    // SAFETY: the buffer's length bounds the copy.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            handle,
            &mut path,
            GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_OPENED.0 | VOLUME_NAME_NT.0),
        )
    } as usize;
    (length > 0 && length < path.len()).then(|| String::from_utf16_lossy(&path[..length]))
}

/// `path` is `device` or lies under it.
fn within(path: &str, device: &str) -> bool {
    path.len() >= device.len()
        && path.is_char_boundary(device.len())
        && path[..device.len()].eq_ignore_ascii_case(device)
        && path[device.len()..]
            .chars()
            .next()
            .is_none_or(|next| next == '\\')
}

#[cfg(test)]
#[path = "tests/holders.rs"]
mod tests;
