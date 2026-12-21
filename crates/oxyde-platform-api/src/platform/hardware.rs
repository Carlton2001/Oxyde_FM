use std::path::Path;
#[cfg(windows)]
use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDriveTypeW};
/// Verbatim prefixes (`\\?\C:\`, `\\?\UNC\host\`) name the same drive or share;
/// strip them so they are not mistaken for UNC network paths.
#[cfg(target_os = "windows")]
pub fn plain_path(path: &Path) -> std::borrow::Cow<'_, str> {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}").into()
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned().into()
    } else {
        text
    }
}

/// The ASCII drive letter of `C:...`; `None` for any other start, including a
/// non-ASCII first character that a byte slice would cut in half.
#[cfg(target_os = "windows")]
pub fn drive_letter(path: &str) -> Option<char> {
    match path.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => {
            Some(char::from(*letter).to_ascii_uppercase())
        }
        _ => None,
    }
}

pub fn is_network_path(path: &Path) -> bool {
    #[cfg(not(target_os = "windows"))]
    let _ = path;
    #[cfg(target_os = "windows")]
    {
        let path_str = plain_path(path);
        if path_str.starts_with("\\\\") {
            return true;
        }

        if let Some(letter) = drive_letter(&path_str) {
            let root_path = format!("{letter}:\\");
            let wide_root: Vec<u16> = root_path.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                if GetDriveTypeW(PCWSTR(wide_root.as_ptr())) == 4 {
                    // DRIVE_REMOTE
                    return true;
                }
            }
        }
    }
    false
}
