//! The items of the home trash and of the trash of each mount, by the rules of the `trash`
//! crate: it refuses them all once a mount has a name that is not UTF-8, and leaves out the
//! items whose date it cannot read, which then only take room.
use super::super::linux_volumes::unescape_bytes;
use super::percent_decode;
use super::transfer::record_bytes;
use chrono::{Local, NaiveDateTime, TimeDelta, TimeZone};
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// No trash there. What `autofs` mounts on demand is then a mount itself.
const WITHOUT_FILES: [&[u8]; 18] = [
    b"autofs",
    b"binfmt_misc",
    b"bpf",
    b"cgroup",
    b"cgroup2",
    b"configfs",
    b"debugfs",
    b"devpts",
    b"efivarfs",
    b"fusectl",
    b"hugetlbfs",
    b"mqueue",
    b"nsfs",
    b"proc",
    b"pstore",
    b"securityfs",
    b"sysfs",
    b"tracefs",
];

/// Where a system drive mounted on demand, such as the boot one, holds no trash of the user.
const SYSTEM: [&str; 4] = ["/boot", "/efi", "/proc", "/sys"];
/// How long the drives mounted on demand may hold the listing.
const ON_DEMAND: Duration = Duration::from_secs(5);

pub(in crate::platform) fn list() -> Result<Vec<trash::TrashItem>, String> {
    let table = || {
        std::fs::read("/proc/self/mountinfo")
            .map_err(|error| format!("/proc/self/mountinfo: {error}"))
    };
    let mut mounts = table()?;
    let waiting = on_demand(&mounts);
    if !waiting.is_empty() {
        look_into(&waiting, ON_DEMAND, |top| {
            let _ = std::fs::symlink_metadata(top.join(".Trash"));
        });
        mounts = table()?;
    }
    let mut trashes: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Some(home) = super::send::home_trash().filter(|home| home.is_dir()) {
        // A relative path, which no program writes there, starts from the data folder.
        let top = home.parent().unwrap_or(&home).to_path_buf();
        trashes.push((home, top));
    }
    let uid = rustix::process::getuid().as_raw().to_string();
    for top in mount_points(&mounts) {
        for trash in mount_trashes(&top, &uid) {
            if !trashes.iter().any(|(known, _)| *known == trash) {
                trashes.push((trash, top.clone()));
            }
        }
    }
    Ok(trashes
        .iter()
        .flat_map(|(trash, top)| items(trash, top))
        .collect())
}

fn mount_points(table: &[u8]) -> Vec<PathBuf> {
    points(table, |kind, _| !WITHOUT_FILES.contains(&kind))
}

/// The folders of the drives mounted on demand (`x-systemd.automount`) that are not mounted
/// now. An indirect `autofs` names none: its folder only gets one for each name asked for.
fn on_demand(table: &[u8]) -> Vec<PathBuf> {
    let direct = |options: &[u8]| {
        options
            .split(|byte| *byte == b',')
            .any(|it| it == b"direct")
    };
    let mounted = points(table, |kind, _| kind != b"autofs");
    let mut waiting = points(table, |kind, options| kind == b"autofs" && direct(options));
    waiting.retain(|point| {
        mounted.binary_search(point).is_err()
            && !SYSTEM.iter().any(|system| point.starts_with(system))
    });
    waiting
}

/// The mount points whose type and options `kept` accepts, sorted.
/// `id parent dev root point options [optional…] - fs_type source super_options`
fn points(table: &[u8], kept: impl Fn(&[u8], &[u8]) -> bool) -> Vec<PathBuf> {
    let mut points: Vec<PathBuf> = table
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut fields = line.split(|byte| *byte == b' ');
            let point = fields.nth(4)?;
            let mut filesystem = fields.skip_while(|field| *field != b"-").skip(1);
            let kind = filesystem.next()?;
            let options = filesystem.nth(1).unwrap_or_default();
            (point.starts_with(b"/") && kept(kind, options))
                .then(|| OsString::from_vec(unescape_bytes(point)).into())
        })
        .collect();
    points.sort();
    points.dedup();
    points
}

/// Has `look` mount the drives of `tops`, each on a thread of its own that a dead server may
/// keep. Returns once they have answered, or `patience` after they were first asked: one
/// still silent from an earlier listing holds no other.
fn look_into(tops: &[PathBuf], patience: Duration, look: impl Fn(&Path) + Clone + Send + 'static) {
    static ASKED: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());
    static ANSWERED: Condvar = Condvar::new();
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    for top in tops {
        if asked.iter().any(|(known, _)| known == top) {
            continue;
        }
        let (look, drive) = (look.clone(), top.clone());
        let looking = std::thread::Builder::new().name("oxyde-trash-mount".into());
        let looking = looking.spawn(move || {
            look(&drive);
            let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
            asked.retain(|(known, _)| *known != drive);
            ANSWERED.notify_all();
        });
        match looking {
            Ok(_) => asked.push((top.clone(), Instant::now())),
            Err(error) => {
                log::warn!(target: "oxyde::trash", "stage=mount top={top:?} error={error}")
            }
        }
    }
    loop {
        let now = Instant::now();
        let left = asked
            .iter()
            .filter(|(known, _)| tops.contains(known))
            .filter_map(|(_, since)| (*since + patience).checked_duration_since(now))
            .max()
            .filter(|left| !left.is_zero());
        let Some(left) = left else {
            return;
        };
        let answer = ANSWERED.wait_timeout(asked, left);
        asked = answer.unwrap_or_else(PoisonError::into_inner).0;
    }
}

/// `.Trash/$uid`, in a sticky `.Trash` that is no link, and `.Trash-$uid`.
fn mount_trashes(top: &Path, uid: &str) -> Vec<PathBuf> {
    let shared = top.join(".Trash");
    let prepared = std::fs::symlink_metadata(&shared)
        .is_ok_and(|status| status.is_dir() && status.mode() & 0o1000 != 0);
    prepared
        .then(|| shared.join(uid))
        .into_iter()
        .chain([top.join(format!(".Trash-{uid}"))])
        .filter(|trash| trash.is_dir())
        .collect()
}

fn items(trash: &Path, top: &Path) -> Vec<trash::TrashItem> {
    let info = trash.join("info");
    let records = match std::fs::read_dir(&info) {
        Ok(records) => records,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                log::warn!(target: "oxyde::trash", "stage=list info={info:?} error={error}");
            }
            return Vec::new();
        }
    };
    records
        .filter_map(Result::ok)
        .filter(|record| record.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|record| {
            let path = record.path();
            // It may have gone since.
            let content = File::open(&path).and_then(|mut file| record_bytes(&mut file));
            let content = content
                .inspect_err(|error| log::debug!("Trash record {path:?} not read: {error}"))
                .ok()?;
            let Some((original, deleted)) = read(&content, top) else {
                log::warn!(target: "oxyde::trash", "stage=list invalid_record={path:?}");
                return None;
            };
            Some(trash::TrashItem {
                id: path.into_os_string(),
                name: original.file_name()?.to_os_string(),
                original_parent: original.parent()?.to_path_buf(),
                // As the crate gives a record without a date.
                time_deleted: deleted.unwrap_or(-1),
            })
        })
        .collect()
}

/// The original path of a record, and its date in seconds. Other lines are ignored, and the
/// first of each key counts.
fn read(record: &[u8], top: &Path) -> Option<(PathBuf, Option<i64>)> {
    let mut lines = record.split(|byte| *byte == b'\n');
    if lines.next()?.trim_ascii() != b"[Trash Info]" {
        return None;
    }
    let (mut path, mut date) = (None, None);
    for line in lines {
        let Some(equal) = line.iter().position(|byte| *byte == b'=') else {
            continue;
        };
        let value = line[equal + 1..].trim_ascii();
        match line[..equal].trim_ascii() {
            b"Path" => path = path.or(Some(value)),
            b"DeletionDate" => date = date.or(Some(value)),
            _ => {}
        }
    }
    let path = PathBuf::from(OsString::from_vec(percent_decode(path?)));
    let climbs = |path: &Path| path.components().any(|part| part == Component::ParentDir);
    if path.file_name().is_none()
        || path.as_os_str().as_bytes().contains(&0)
        || (path.is_relative() && climbs(&path))
    {
        return None;
    }
    Some((top.join(path), date.and_then(seconds)))
}

/// An hour that daylight saving skipped stands for the one after it.
fn seconds(date: &[u8]) -> Option<i64> {
    let date = std::str::from_utf8(date).ok()?;
    let date = NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S").ok()?;
    let at = |date: NaiveDateTime| Local.from_local_datetime(&date).earliest();
    at(date)
        .or_else(|| at(date.checked_add_signed(TimeDelta::hours(1))?))
        .map(|date| date.timestamp())
}

#[cfg(test)]
#[path = "tests/listing.rs"]
mod tests;
