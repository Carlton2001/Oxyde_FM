//! The names that only Linux takes, such as `a:b`, on the volumes made for Windows: FAT, exFAT,
//! NTFS and shares. As in Nautilus, `_` stands for what they refuse, and spaces at the end go.
use super::linux_file_names::{caseless_fuse, fuse_type, FUSE};
use rustix::fs::{AtFlags, Mode, OFlags};
use rustix::io::Errno;
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    os::fd::OwnedFd,
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// vfat, msdos and exFAT, which refuse them or change them on their own.
const ALWAYS: [i64; 2] = [0x4d44, 0x2011_bab0];
/// ntfs3, smbfs, CIFS and SMB2/3: their options or their server tell.
const TRIED: [i64; 4] = [0x7366_746e, 0x517b, 0xff53_4d42, 0xfe53_4d42];

fn forbidden(character: char) -> bool {
    character.is_ascii_control() || "<>:\"\\|?*".contains(character)
}

/// The name to give an item called `name` in `folder`, whose volume refuses that one.
pub(super) fn accepted(folder: &Path, name: &OsStr) -> Option<OsString> {
    let replacement = replaced(name)?;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    // The folder may be about to be created.
    let mut existing = folder.ancestors();
    let (folder, held) = existing.find_map(|folder| {
        let held = rustix::fs::open(folder, flags, Mode::empty()).ok()?;
        Some((folder, held))
    })?;
    refuses(folder, held, name).then_some(replacement)
}

/// `name` as Windows takes it. None when it is already so.
fn replaced(name: &OsStr) -> Option<OsString> {
    let name = name.to_str()?;
    let shown = match name.trim_end_matches(' ') {
        "" => name,
        shown => shown,
    };
    let mut replacement = shown.replace(forbidden, "_");
    if replacement.ends_with('.') {
        replacement.pop();
        replacement.push('_');
    }
    (replacement != name).then(|| replacement.into())
}

#[allow(
    clippy::unnecessary_cast,
    reason = "`f_type` is narrower on 32-bit targets"
)]
fn refuses(folder: &Path, held: OwnedFd, name: &OsStr) -> bool {
    let held = std::fs::File::from(held);
    let Ok(kind) = rustix::fs::fstatfs(&held).map(|status| status.f_type as i64) else {
        return false;
    };
    if ALWAYS.contains(&kind) {
        return true;
    }
    let mut share = OsString::new();
    if kind == FUSE {
        let gvfs = super::linux_gio::fuse_root();
        // One mount serves them all, the clouds among them.
        if let Some(mount) = gvfs.and_then(|root| folder.strip_prefix(root).ok()?.iter().next()) {
            if !mount.to_string_lossy().starts_with("smb-share:") {
                return false;
            }
            share = mount.to_os_string();
        } else if !fuse_type(&held).is_some_and(|kind| caseless_fuse(&kind)) {
            return false;
        }
    } else if !TRIED.contains(&kind) {
        return false;
    }
    let Ok(device) = rustix::fs::fstat(&held).map(|status| status.st_dev as u64) else {
        return false;
    };
    known((device, share, special(name)), |special| {
        tried(&held, special)
    })
}

/// What `name` has that Windows refuses, each once, at the end if it is there.
fn special(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    let mut found: Vec<char> = name.chars().filter(|it| forbidden(*it)).collect();
    found.sort_unstable();
    found.dedup();
    let end = name.chars().last().filter(|last| ['.', ' '].contains(last));
    found.into_iter().chain([end.unwrap_or('-')]).collect()
}

type Volume = (u64, OsString, String);

/// The same names come back at each step of a transfer: the volume is tried once for them all,
/// and again when `refused` could not tell.
fn known(volume: Volume, refused: impl FnOnce(&str) -> Option<bool>) -> bool {
    const KEPT: Duration = Duration::from_secs(30);
    static KNOWN: Mutex<Option<HashMap<Volume, (Instant, bool)>>> = Mutex::new(None);
    let answers = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let mut known = answers();
        let known = known.get_or_insert_default();
        // Another volume may have its number by then.
        known.retain(|_, (since, _)| since.elapsed() <= KEPT);
        if let Some((_, answer)) = known.get(&volume) {
            return *answer;
        }
    }
    // A slow server holds up nobody else.
    let Some(answer) = refused(&volume.2) else {
        return false;
    };
    let kept = (Instant::now(), answer);
    answers().get_or_insert_default().insert(volume, kept);
    answer
}

/// Whether `folder` refuses a file whose name has `special`. Only its creation tells: a name
/// the volume takes stays as it is. None when something else stopped it, such as a missing
/// right or a full volume, which the transfer meets in its turn.
fn tried(folder: &std::fs::File, special: &str) -> Option<bool> {
    let name = format!(".oxyde-{}{special}", uuid::Uuid::new_v4().simple());
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
    match rustix::fs::openat(folder, &name, flags, Mode::RUSR | Mode::WUSR) {
        Ok(file) => {
            drop(file);
            if let Err(error) = rustix::fs::unlinkat(folder, &name, AtFlags::empty()) {
                log::warn!("Trial file {name:?} left behind: {error}");
            }
            Some(false)
        }
        // What a server calls an invalid name comes back as a missing one.
        Err(Errno::INVAL | Errno::ILSEQ | Errno::NOENT) => Some(true),
        Err(error) => {
            log::info!("The names of a volume could not be tried: {error}");
            None
        }
    }
}

#[cfg(test)]
#[path = "linux_refused_names/tests/names.rs"]
mod tests;
