use crate::models::CommandError;
use crate::utils::path_security::{check_last_name, validate_path};
use log::info;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Shell::DROPFILES;

pub(super) mod picture;

/// Clipboard managers open it for a moment after each copy.
pub(super) const ATTEMPTS: u32 = 20;
pub(super) const PAUSE: Duration = Duration::from_millis(50);

fn registered_format(name: &std::ffi::CStr) -> Result<u32, CommandError> {
    use windows::core::PCSTR;
    use windows::Win32::System::DataExchange::RegisterClipboardFormatA;
    let format = unsafe { RegisterClipboardFormatA(PCSTR(name.as_ptr().cast())) };
    if format == 0 {
        return Err(CommandError::SystemError(format!(
            "Cannot register clipboard format {name:?}: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(format)
}

fn malformed(format: &str, detail: &str) -> CommandError {
    CommandError::SystemError(format!("Invalid {format} clipboard data: {detail}"))
}

/// The clipboard open for reading. One thread at a time: without a window, Windows lets
/// a second one open it too, whose end would close it under the first.
struct ClipboardReadSession {
    _turn: std::sync::MutexGuard<'static, ()>,
}
impl ClipboardReadSession {
    fn open() -> windows::core::Result<Self> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        unsafe { OpenClipboard(None) }?;
        Ok(Self { _turn: turn })
    }

    /// As `open`, waiting while another application holds the clipboard, for a second.
    fn wait() -> windows::core::Result<Self> {
        let mut attempt = 1;
        loop {
            match Self::open() {
                Err(_) if attempt < ATTEMPTS => std::thread::sleep(PAUSE),
                result => return result,
            }
            attempt += 1;
        }
    }
}
impl Drop for ClipboardReadSession {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// A borrowed system allocation: unlock it on every exit, never free it.
struct LockedClipboardData {
    handle: HGLOBAL,
    pointer: *const u8,
    length: usize,
}
impl LockedClipboardData {
    /// # Safety
    /// The caller must keep the allocation alive and unchanged until Drop, either
    /// by holding the clipboard open or by owning the allocation.
    unsafe fn new(handle: HANDLE) -> Result<Self, CommandError> {
        let handle = HGLOBAL(handle.0);
        let length = unsafe { GlobalSize(handle) };
        if length == 0 || length > isize::MAX as usize {
            return Err(malformed("global memory", "invalid allocation size"));
        }
        let pointer = unsafe { GlobalLock(handle) }.cast::<u8>();
        if pointer.is_null() {
            return Err(CommandError::SystemError(format!(
                "Cannot lock clipboard data: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(Self {
            handle,
            pointer,
            length,
        })
    }
    fn bytes(&self) -> &[u8] {
        // GlobalSize bounds the allocation; the caller keeps it alive and unchanged.
        unsafe { std::slice::from_raw_parts(self.pointer, self.length) }
    }
}
impl Drop for LockedClipboardData {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.handle);
        }
    }
}

pub(super) fn parse_dropfiles(bytes: &[u8]) -> Result<Vec<String>, CommandError> {
    let header_size = std::mem::size_of::<DROPFILES>();
    if bytes.len() < header_size {
        return Err(malformed("CF_HDROP", "truncated header"));
    }
    // Decode bytes rather than dereferencing potentially unaligned external data.
    let offset = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    if offset < header_size || offset > bytes.len() {
        return Err(malformed(
            "CF_HDROP",
            "file list offset outside the payload",
        ));
    }
    let wide_offset = std::mem::offset_of!(DROPFILES, fWide);
    let wide = u32::from_le_bytes(bytes[wide_offset..wide_offset + 4].try_into().unwrap());
    if wide == 0 {
        // Preserve the existing behavior for unsupported ANSI file lists.
        return Ok(Vec::new());
    }
    let mut characters = bytes[offset..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    let mut files = Vec::new();
    let mut name = Vec::new();
    while let Some(character) = characters.next() {
        if character != 0 {
            name.push(character);
        } else if name.is_empty() {
            if files.is_empty() && characters.next() != Some(0) {
                return Err(malformed("CF_HDROP", "missing empty-list terminator"));
            }
            // GlobalSize may include unused padding after the logical payload.
            return Ok(files);
        } else {
            // A name with a lone surrogate keeps it, as `path_text` writes it.
            let path = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&name);
            files.push(crate::utils::path_text::encode(std::path::Path::new(&path)));
            name.clear();
        }
    }
    Err(malformed("CF_HDROP", "missing double-null terminator"))
}

/// The paths Oxyde published for files of a phone.
fn parse_portable_files(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let mut paths = Vec::new();
    for path in units.split(|unit| *unit == 0) {
        // GlobalSize may include unused padding after the end.
        if path.is_empty() {
            break;
        }
        paths.push(String::from_utf16_lossy(path));
    }
    paths
}

fn parse_drop_effect(bytes: &[u8]) -> Result<bool, CommandError> {
    let effect = bytes
        .get(..4)
        .ok_or_else(|| malformed("Preferred DropEffect", "truncated effect"))?;
    Ok(u32::from_le_bytes(effect.try_into().unwrap()) == 2)
}

fn offers(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// The data of `format`, `None` when it is not offered. The clipboard must be open, and
/// stay so while the data is used.
fn offered_data(format: u32) -> Result<Option<LockedClipboardData>, CommandError> {
    if !offers(format) {
        return Ok(None);
    }
    match unsafe { GetClipboardData(format) } {
        Ok(handle) => unsafe { LockedClipboardData::new(handle) }.map(Some),
        // The shell's own Paste may still get files the source could not give as paths.
        Err(_) if super::windows_system_paste::available() => Ok(None),
        Err(error) => Err(CommandError::SystemError(format!(
            "Cannot read the files on the clipboard: {error}"
        ))),
    }
}

pub(super) fn has_file_format() -> bool {
    offers(CF_HDROP.0 as u32)
        || registered_format(super::windows_clipboard_write::PORTABLE_FILES).is_ok_and(offers)
}

pub fn get_clipboard_files() -> Result<(Vec<String>, bool), CommandError> {
    if !has_file_format() {
        return Ok((Vec::new(), false));
    }
    // Held by another application, it is not an empty one.
    let session = ClipboardReadSession::wait().map_err(|error| {
        log::warn!("The clipboard cannot be opened: {error}");
        CommandError::SystemError(crate::models::error::CLIPBOARD_BUSY.into())
    })?;
    let portable_format = registered_format(super::windows_clipboard_write::PORTABLE_FILES)?;
    let mut portable = false;
    let files = match offered_data(CF_HDROP.0 as u32)? {
        Some(data) => parse_dropfiles(data.bytes())?,
        None => match offered_data(portable_format)? {
            Some(data) => {
                portable = true;
                parse_portable_files(data.bytes())
            }
            None => return Ok((Vec::new(), false)),
        },
    };
    let mut is_cut = false;
    if !files.is_empty() {
        let format = registered_format(c"Preferred DropEffect")?;
        if offers(format) {
            let handle = unsafe { GetClipboardData(format) }.map_err(|error| {
                CommandError::SystemError(format!("Cannot read clipboard drop effect: {error}"))
            })?;
            let data = unsafe { LockedClipboardData::new(handle) }?;
            // A present but truncated effect is an error, not an implicit Copy.
            is_cut = parse_drop_effect(data.bytes())?;
        }
    }
    // Closed before the checks below: a path on a slow share must not keep every other
    // application from reading or writing the clipboard while it times out.
    drop(session);
    // A source may publish paths before writing them (VMware Tools stages host
    // folders only when the shell pastes): leave those to the shell's Paste. Some
    // missing among existing ones is a stale selection, which Oxyde's paste reports.
    // Oxyde alone publishes those of a phone, whose copy tells what is missing.
    if !portable && !files.iter().any(|path| readable(path)) {
        return Ok((Vec::new(), false));
    }
    Ok((files, is_cut))
}

/// Whether Oxyde can read `path` itself: on the disk, or inside an archive that is there.
fn readable(path: &str) -> bool {
    let path = crate::utils::path_text::decode(path);
    std::fs::symlink_metadata(&path).is_ok()
        || crate::utils::archive::resolve_virtual_path(&path).is_some()
}

pub fn set_clipboard_files(paths: Vec<String>, is_cut: bool) -> Result<(), CommandError> {
    info!("Setting clipboard (cut={}): {:?}", is_cut, paths);
    if paths
        .iter()
        .any(|path| super::windows_portable::is_path(path))
    {
        return super::windows_clipboard_write::set_portable_files(&paths, is_cut);
    }
    // Refused rather than put under the name of its twin.
    paths.iter().try_for_each(|path| check_last_name(path))?;
    let validated_paths: Vec<String> = paths
        .iter()
        .map(|p| validate_path(p).map(|pb: std::path::PathBuf| pb.to_string_lossy().to_string()))
        .collect::<Result<Vec<String>, CommandError>>()?;

    let transfer_paths: Vec<_> = validated_paths
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    let trash_entries = super::platform()
        .trash_transfer_entries(&transfer_paths)
        .map_err(CommandError::TrashError)?;
    if !trash_entries.is_empty() {
        return super::windows_trash_clipboard::set_files(transfer_paths, is_cut)
            .map_err(CommandError::SystemError);
    }

    super::windows_clipboard_write::set_files(&validated_paths, is_cut)
}

pub fn set_clipboard_text(text: String) -> Result<(), CommandError> {
    super::windows_clipboard_write::set_text(&text)
}

#[cfg(test)]
#[path = "clipboard/tests/readable.rs"]
mod readable_tests;

#[cfg(test)]
#[path = "clipboard/tests/portable.rs"]
mod portable_tests;

#[cfg(test)]
mod read_tests {
    use super::*;

    fn fixture(names: &[&str], offset: usize) -> Vec<u8> {
        let mut bytes = vec![0; offset];
        bytes[..4].copy_from_slice(&(offset as u32).to_le_bytes());
        let wide = std::mem::offset_of!(DROPFILES, fWide);
        bytes[wide..wide + 4].copy_from_slice(&1_u32.to_le_bytes());
        for name in names {
            for unit in name.encode_utf16().chain(Some(0)) {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
        }
        if names.is_empty() {
            bytes.extend_from_slice(&0_u16.to_le_bytes());
        }
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes
    }

    #[test]
    fn valid_unicode_and_unc_lists_allow_unaligned_offsets_and_unused_padding() {
        let names = [
            r"C:\école\Fichier 🦀.txt",
            r"\\serveur\partage\Deuxième.txt",
        ];
        for offset in [
            std::mem::size_of::<DROPFILES>(),
            std::mem::size_of::<DROPFILES>() + 1,
        ] {
            let bytes = fixture(&names, offset);
            assert_eq!(parse_dropfiles(&bytes).unwrap(), names);
            let mut padded = bytes.clone();
            padded.extend_from_slice(&[0xff, 0xff, 0x7f]);
            assert_eq!(parse_dropfiles(&padded).unwrap(), names);
            let mut unaligned = vec![0x7f];
            unaligned.extend_from_slice(&bytes);
            assert_eq!(parse_dropfiles(&unaligned[1..]).unwrap(), names);
        }
    }

    #[test]
    fn every_truncated_prefix_of_a_valid_list_is_rejected() {
        let bytes = fixture(
            &[r"C:\First.txt", r"C:\Second école.txt"],
            std::mem::size_of::<DROPFILES>(),
        );
        for length in 0..bytes.len() {
            assert!(
                parse_dropfiles(&bytes[..length]).is_err(),
                "prefix length {length}"
            );
        }
        assert_eq!(parse_dropfiles(&bytes).unwrap().len(), 2);
    }

    #[test]
    fn offsets_into_header_or_beyond_allocation_are_rejected() {
        let original = fixture(&[r"C:\File.txt"], std::mem::size_of::<DROPFILES>());
        for offset in (0..std::mem::size_of::<DROPFILES>() as u32).chain([
            original.len() as u32,
            original.len() as u32 + 1,
            u32::MAX,
        ]) {
            let mut bytes = original.clone();
            bytes[..4].copy_from_slice(&offset.to_le_bytes());
            assert!(parse_dropfiles(&bytes).is_err(), "offset {offset}");
        }
    }

    #[test]
    fn a_lone_surrogate_name_is_kept_escaped_after_a_valid_path() {
        let mut bytes = fixture(&[r"C:\First.txt"], std::mem::size_of::<DROPFILES>());
        bytes.truncate(bytes.len() - 2);
        for unit in [0xd800_u16, 0, 0] {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let files = parse_dropfiles(&bytes).unwrap();
        assert_eq!(files[0], r"C:\First.txt");
        use std::os::windows::ffi::OsStrExt;
        let decoded: Vec<u16> = crate::utils::path_text::decode(&files[1])
            .as_os_str()
            .encode_wide()
            .collect();
        assert_eq!(decoded, [0xd800]);
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn empty_lists_require_two_nulls_and_ansi_lists_remain_unsupported() {
        let empty = fixture(&[], std::mem::size_of::<DROPFILES>());
        assert!(parse_dropfiles(&empty).unwrap().is_empty());
        assert!(parse_dropfiles(&empty[..empty.len() - 2]).is_err());
        let mut ansi = fixture(&[r"C:\File.txt"], std::mem::size_of::<DROPFILES>());
        let wide = std::mem::offset_of!(DROPFILES, fWide);
        ansi[wide..wide + 4].fill(0);
        ansi.truncate(std::mem::size_of::<DROPFILES>());
        ansi.extend_from_slice(b"C:\\File.txt\0\0");
        assert!(parse_dropfiles(&ansi).unwrap().is_empty());
    }

    #[test]
    fn truncated_drop_effect_is_rejected_without_implicitly_copying() {
        let effect = 2_u32.to_le_bytes();
        for length in 0..4 {
            assert!(parse_drop_effect(&effect[..length]).is_err());
        }
        assert!(parse_drop_effect(&effect).unwrap());
        for value in [0_u32, 1, 3, u32::MAX] {
            assert!(!parse_drop_effect(&value.to_le_bytes()).unwrap());
        }
        assert!(parse_drop_effect(&[2, 0, 0, 0, 0xff]).unwrap());
    }

    struct OwnedFixture(HGLOBAL);
    impl OwnedFixture {
        fn new(bytes: &[u8]) -> Self {
            use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.unwrap();
            let fixture = Self(handle);
            let pointer = unsafe { GlobalLock(handle) }.cast::<u8>();
            assert!(!pointer.is_null());
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
                let _ = GlobalUnlock(handle);
            }
            fixture
        }
    }
    impl Drop for OwnedFixture {
        fn drop(&mut self) {
            // GlobalFree succeeds with NULL; this binding maps it to Err(S_OK).
            let result = unsafe {
                windows::Win32::Foundation::SetLastError(windows::Win32::Foundation::ERROR_SUCCESS);
                windows::Win32::Foundation::GlobalFree(Some(self.0))
            };
            assert!(
                matches!(&result, Err(error) if error.code().is_ok()),
                "fixture free failed: {result:?}"
            );
        }
    }

    #[test]
    fn native_borrowed_buffers_are_unlocked_but_never_freed_by_the_reader() {
        use windows::Win32::System::Memory::GlobalFlags;
        let names = [r"C:\Fichier école 🦀.txt", r"\\serveur\partage\Fichier.txt"];
        let valid = fixture(&names, std::mem::size_of::<DROPFILES>());
        for bytes in [valid, vec![0; std::mem::size_of::<DROPFILES>()]] {
            let owned = OwnedFixture::new(&bytes);
            let result = {
                let borrowed = unsafe { LockedClipboardData::new(HANDLE(owned.0 .0)) }.unwrap();
                assert_eq!(unsafe { GlobalFlags(owned.0) } & 0xff, 1);
                parse_dropfiles(borrowed.bytes())
            };
            assert_eq!(unsafe { GlobalFlags(owned.0) } & 0xff, 0);
            assert!(unsafe { GlobalSize(owned.0) } >= bytes.len());
            if bytes[0] == 0 {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap(), names);
            }
        }
    }
}
