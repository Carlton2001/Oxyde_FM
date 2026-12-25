//! Folders the system and the installed applications fill, which a duplicate search passes
//! over: their identical files are needed where they are.
use std::path::Path;

/// The root folders that are not the users'. Removable media, under `/run/media`, are drives
/// of their own: a search asked for there does not pass here.
const AT_ROOT: [&str; 18] = [
    "/bin", "/boot", "/dev", "/etc", "/gnu", "/lib", "/lib32", "/lib64", "/nix", "/opt", "/ostree",
    "/proc", "/run", "/sbin", "/snap", "/sys", "/sysroot", "/usr",
];

/// What applications fill in the user's own folder.
const AT_HOME: [&str; 5] = [".cache", ".config", ".local", ".var", "snap"];

pub(super) fn is_managed(path: &Path, home: Option<&Path>) -> bool {
    if AT_ROOT.iter().any(|root| path == Path::new(root)) {
        return true;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    // The immutable Fedora systems keep the users' folders in `/var/home`.
    if parent == Path::new("/var") {
        return name != "home";
    }
    home == Some(parent) && AT_HOME.iter().any(|managed| name == *managed)
}

#[cfg(test)]
#[path = "linux_managed_folders/tests/managed.rs"]
mod tests;
