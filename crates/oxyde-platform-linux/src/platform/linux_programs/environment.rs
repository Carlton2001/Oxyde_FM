//! The environment a program receives: the session's, as if the desktop started it.
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

pub(super) type Environment = Vec<(OsString, OsString)>;
/// Variables Oxyde changed, with the value it received.
pub(super) type Replaced = [(&'static str, Option<OsString>)];

/// Set by an AppImage for itself; its folders are in other variables too.
const APPIMAGE: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
/// Meant for the process that received them.
const LAUNCH: [&str; 2] = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];

/// What Oxyde changed for itself: the portable temporary folder and the GPU choice.
fn replaced() -> Vec<(&'static str, Option<OsString>)> {
    let mut replaced = oxyde_platform_api::app_paths::replaced_environment().to_vec();
    replaced.extend(super::super::linux_gpu::own_variable().map(|name| (name, None)));
    replaced
}

pub(super) fn of_program() -> Environment {
    cleaned(std::env::vars_os().collect(), &replaced())
}

/// `variables` without what was `replaced`, what only this launch meant and what an
/// AppImage added: its folders in the search paths would break other programs.
pub(super) fn cleaned(variables: Environment, replaced: &Replaced) -> Environment {
    let appimage = variables
        .iter()
        .find(|(name, _)| name == "APPDIR")
        .map(|(_, folder)| folder.clone())
        .filter(|folder| Path::new(folder).is_absolute());
    let mut cleaned: Environment = variables
        .into_iter()
        .filter(|(name, _)| {
            let is_one_of = |list: &[&str]| list.iter().any(|known| name == known);
            !is_one_of(&LAUNCH)
                && !(appimage.is_some() && is_one_of(&APPIMAGE))
                && !replaced.iter().any(|(known, _)| name == known)
        })
        .filter_map(|(name, value)| match &appimage {
            Some(folder) => without_folder(&value, folder).map(|value| (name, value)),
            None => Some((name, value)),
        })
        .collect();
    cleaned.extend(
        replaced
            .iter()
            .filter_map(|(name, value)| Some((OsString::from(name), value.clone()?))),
    );
    cleaned
}

/// The `:` separated `value` without its entries inside `folder`; None once empty that way.
fn without_folder(value: &OsStr, folder: &OsStr) -> Option<OsString> {
    let entries: Vec<&[u8]> = value.as_bytes().split(|&byte| byte == b':').collect();
    let kept: Vec<&[u8]> = entries
        .iter()
        .copied()
        .filter(|entry| !Path::new(OsStr::from_bytes(entry)).starts_with(folder))
        .collect();
    if kept.len() == entries.len() {
        return Some(value.to_owned());
    }
    (!kept.is_empty()).then(|| OsString::from_vec(kept.join(&b':')))
}
