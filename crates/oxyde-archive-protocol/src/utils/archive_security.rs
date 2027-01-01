//! Lexical validation only. The host holds the actual extraction directories.
use oxyde_core::models::error::MemberNameFailure;
use std::io;
use std::path::{Path, PathBuf};

pub fn relative_archive_path(name: &str) -> io::Result<PathBuf> {
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(unsafe_name(name));
    }
    let mut path = PathBuf::new();
    for part in normalized
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
    {
        if part == ".."
            || part.chars().any(char::is_control)
            || (cfg!(windows) && windows_unsafe(part))
        {
            return Err(unsafe_name(name));
        }
        path.push(part);
    }
    Ok(path)
}

/// Why an archive does not take the name of `path`: it would hold another one, its names being
/// Unicode and a `\` separating folders there, which Linux takes in a name; or it would be
/// refused when read back (`relative_archive_path`), as one ending with a dot on Windows.
pub fn refused_name(path: &Path) -> Option<MemberNameFailure> {
    let name = path.file_name()?.to_str();
    let held = name.is_some_and(|name| {
        (cfg!(windows) || !name.contains('\\')) && relative_archive_path(name).is_ok()
    });
    (!held).then(|| MemberNameFailure {
        path: path.to_string_lossy().into_owned(),
    })
}

/// Names Windows would read as another file, a stream, a drive or a device.
/// Elsewhere they are ordinary names: `aux.c` in the Linux kernel sources,
/// `12:30.log`.
pub(super) fn windows_unsafe(part: &str) -> bool {
    part.ends_with(['.', ' '])
        || part.contains(['<', '>', ':', '"', '|', '?', '*'])
        || reserved_windows_name(part)
}

/// A device name Windows opens whatever the folder or extension: `NUL.txt`, `COM1`.
pub fn reserved_windows_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

pub fn unsafe_name(name: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("Unsafe archive entry path: {name}"),
    )
}

#[cfg(test)]
#[path = "archive_security/tests/names.rs"]
mod name_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_windows_prefixes_streams_devices_and_ambiguous_components() {
        for name in [
            "../outside",
            "a/../C:victim.txt",
            "\\\\server\\share\\file",
            "a\0b",
        ] {
            assert!(relative_archive_path(name).is_err(), "accepted {name:?}");
        }
        for name in [
            "a/C:victim.txt",
            "C:/outside",
            "file:extra",
            "a/.. /file",
            "a./file",
            "NUL.txt",
            "COM1",
            "LPT¹.txt",
        ] {
            assert_eq!(
                relative_archive_path(name).is_err(),
                cfg!(windows),
                "{name:?}"
            );
        }
        assert_eq!(
            relative_archive_path("./école\\folder/file.txt").unwrap(),
            Path::new("école").join("folder/file.txt")
        );
    }
}
