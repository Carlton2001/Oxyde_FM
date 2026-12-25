//! Folders Windows and the installed applications fill, which a duplicate search passes over:
//! their identical files are needed where they are.
use std::path::Path;

/// Their names at the root of a drive: applications go to other drives too.
const AT_DRIVE_ROOT: [&str; 9] = [
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "windowsapps",
    "system volume information",
    "$windows.~bt",
    "$winreagent",
];

/// The root folders of a WSL distribution that are not the user's.
const AT_WSL_ROOT: [&str; 14] = [
    "bin", "boot", "dev", "etc", "lib", "lib64", "mnt", "opt", "proc", "run", "sbin", "snap",
    "sys", "usr",
];

pub(super) fn is_managed(path: &Path, profiles: Option<&Path>) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    if let Some(rest) = path.to_str().and_then(super::wsl_relative) {
        // The distribution, then the folder.
        return rest.split('\\').filter(|part| !part.is_empty()).count() == 2
            && (AT_WSL_ROOT.contains(&name.as_str()) || name == "var");
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent.parent().is_none() {
        return AT_DRIVE_ROOT.contains(&name.as_str());
    }
    // The applications' data of any account.
    name == "appdata"
        && parent.parent().zip(profiles).is_some_and(|(found, root)| {
            found
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&root.as_os_str().to_string_lossy())
        })
}

/// The folder holding the accounts' folders, `C:\Users`.
pub(super) fn profiles() -> Option<&'static Path> {
    static PROFILES: std::sync::LazyLock<Option<std::path::PathBuf>> =
        std::sync::LazyLock::new(|| {
            let public = std::env::var_os("PUBLIC").map(std::path::PathBuf::from)?;
            public.parent().map(Path::to_path_buf)
        });
    PROFILES.as_deref()
}

#[cfg(test)]
#[path = "windows_managed_folders/tests/managed.rs"]
mod tests;
