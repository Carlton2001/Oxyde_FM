//! Names from one side to the other, as a phone takes characters Windows refuses, and those
//! the items of a transfer take on a device.
use super::{Devices, Run};
use crate::platform::FileNameRules;
use crate::systems::copy_output::temporary_name;
use crate::systems::given_names::{GivenNames, Reason};
use std::collections::hash_map::{Entry, HashMap};
use std::ffi::OsStr;
use std::io;
use std::path::Path;

/// The name `name` takes in a folder of the computer.
#[cfg(target_os = "windows")]
pub(crate) fn local(name: &str) -> String {
    let mut local: String = name
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    // Windows drops the dots and the spaces ending a name.
    let kept = local.trim_end_matches(['.', ' ']).len();
    let dropped = local[kept..].len();
    local.replace_range(kept.., &"_".repeat(dropped));
    let stem = local.split('.').next().unwrap_or_default().trim_end();
    if is_device(stem) {
        local.insert(0, '_');
    }
    local
}

#[cfg(target_os = "windows")]
fn is_device(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn local(name: &str) -> String {
    match name {
        "." | ".." => name.replace('.', "_"),
        name => name.replace(['/', '\0'], "_"),
    }
}

/// A name beside `name` for a file not finished yet, or for the one it replaces.
pub(super) fn beside(name: &str) -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    temporary_name(OsStr::new(name), &suffix[..6])
        .to_string_lossy()
        .into_owned()
}

/// The places the items of a transfer take on a device, which tells no case apart. Folders
/// share theirs and merge; any other item is alone in its own.
pub(super) struct Places {
    pub(super) given: GivenNames,
    /// By lower case path: whether a folder has it.
    taken: HashMap<String, bool>,
}

impl Places {
    pub(super) fn new(run: &Run) -> Self {
        let rules = FileNameRules::new(|name| name.to_string_lossy().to_lowercase().into());
        let suffix = run.op.lock().unwrap().copy_name_suffix.clone();
        Self {
            given: GivenNames::new(&suffix, rules),
            taken: HashMap::new(),
        }
    }

    fn take(&mut self, place: &str, is_directory: bool) -> bool {
        match self.taken.entry(place.to_lowercase()) {
            Entry::Vacant(free) => *free.insert(is_directory) == is_directory,
            Entry::Occupied(taken) => is_directory && *taken.get(),
        }
    }

    /// Nothing goes to `place` after all.
    pub(super) fn leave(&mut self, place: &str) {
        self.taken.remove(&place.to_lowercase());
    }

    /// Takes `place` for `source`, a folder or not, or a free name beside it: when `both` are
    /// kept, or when another item of the transfer has it.
    pub(super) fn choose(
        &mut self,
        (run, devices): (&Run, &mut Devices),
        (source, is_directory): (&Path, bool),
        place: String,
        both: bool,
    ) -> io::Result<String> {
        if !both {
            if self.take(&place, is_directory) {
                return Ok(place);
            }
            run.op.lock().unwrap().numbered(source);
        }
        loop {
            let given = devices.give(&self.given, &place, is_directory, Reason::KeptBoth)?;
            if self.take(&given, is_directory) {
                return Ok(given);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/names.rs"]
mod tests;
