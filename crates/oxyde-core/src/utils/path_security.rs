use crate::models::{error::SHELL_NAME_UNADDRESSABLE, CommandError};
use std::path::PathBuf;

/// Validates that a path is absolute and exists (optional).
/// For a File Manager, we generally want to allow access to any valid system path.
/// This prevents relative paths that might be ambiguous.
pub fn validate_path(path_str: &str) -> Result<PathBuf, CommandError> {
    let path = PathBuf::from(path_str);
    if !path.is_absolute() {
        return Err(CommandError::PathError(format!(
            "Path must be absolute: {}",
            path_str
        )));
    }

    // Win32 drops trailing dots and spaces; a verbatim `\\?\` path keeps
    // them, and there `foo.` and `foo` are two files.
    #[cfg(target_os = "windows")]
    let path = if path_str.starts_with(r"\\?\") {
        path
    } else {
        let mut path = path;
        let mut needs_update = None;
        if let Some(file_name) = path.file_name() {
            let name_str = file_name.to_string_lossy();
            let trimmed_name = name_str.trim_end_matches(['.', ' ']);
            if (!trimmed_name.is_empty() || name_str.is_empty()) && trimmed_name != name_str {
                needs_update = Some(trimmed_name.to_string());
            }
        }
        if let Some(new_name) = needs_update {
            path.set_file_name(new_name);
        }
        path
    };

    Ok(path)
}

/// Refuses an item whose name Win32 reads without its trailing dots and spaces: `notes.`
/// would be taken for its twin `notes`, here and in `validate_path`.
pub fn check_last_name(path: &str) -> Result<(), CommandError> {
    let twin = cfg!(target_os = "windows")
        && !path.starts_with(r"\\?\")
        && std::path::Path::new(path)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(['.', ' ']));
    if twin {
        return Err(CommandError::PathError(format!(
            "{SHELL_NAME_UNADDRESSABLE}: {path}"
        )));
    }
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
#[path = "path_security/tests/verbatim.rs"]
mod verbatim_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn test_validate_path_valid_absolute() {
        // Windows style
        assert!(validate_path("C:\\Users\\Test").is_ok());
        assert!(validate_path("D:/Data/Files").is_ok());
    }

    #[test]
    fn test_validate_path_invalid_relative() {
        let result = validate_path("relative/path");
        assert!(result.is_err());
        if let Err(CommandError::PathError(msg)) = result {
            assert!(msg.contains("Path must be absolute"));
        } else {
            panic!("Expected PathError");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_validate_path_traversal() {
        assert!(validate_path("C:\\foo\\..\\bar").is_ok());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_validate_path_drive_absolute() {
        assert!(validate_path("C:/Users").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn test_validate_path_unix_absolute() {
        assert!(validate_path("/Users").is_ok());
    }
}
