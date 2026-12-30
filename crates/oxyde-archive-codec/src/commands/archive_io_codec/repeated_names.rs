//! An archive may hold several members of one name, as `tar -r` appends the next version of a
//! file: the last one is given alone, as GNU tar and 7-Zip leave it on the disk. Names that only
//! differ by case are two files, which the parent refuses where they would be one.
use super::*;
use oxyde_archive_protocol::utils::archive_links::{hard_target, target_text};
use std::collections::HashMap;

/// What each of `members` is sent as, numbered in turn, None when it is not. Each comes with
/// the target of a hard link.
pub(super) fn last_of_each(
    members: impl IntoIterator<Item = (Entry, Option<Vec<u8>>)>,
) -> io::Result<Vec<Option<Entry>>> {
    let mut last = HashMap::new();
    let mut names = Vec::new();
    // Each hard link, with its target and the member that had this name then.
    let mut links = Vec::new();
    let mut entries = Vec::new();
    for (place, (entry, target)) in members.into_iter().enumerate() {
        let name = relative_archive_path(&entry.name)?;
        let name = name.to_string_lossy().replace('\\', "/");
        entries.push(entry);
        let target = target.as_deref().and_then(target_text);
        let target = target.and_then(hard_target);
        names.push(name.clone());
        if let Some(target) = target {
            let known = last.get(&target).copied();
            // A file with several names, archived twice, is a link to itself.
            if target == name && known.is_some() {
                continue;
            }
            links.push((place, target, known));
        }
        last.insert(name, place);
    }
    let kept = |place: usize| last[&names[place]] == place;
    // It shares what another member replaced since: none sent has this content.
    if links.iter().any(|(place, target, known)| {
        kept(*place) && known.is_some_and(|known| last[target] != known)
    }) {
        return Err(invalid());
    }
    let mut id = 0;
    let sent = entries.into_iter().enumerate().map(|(place, entry)| {
        kept(place).then(|| {
            id += 1;
            Entry {
                id: id - 1,
                ..entry
            }
        })
    });
    Ok(sent.collect())
}

/// Sends the manifest of `members` as `last_of_each`. The number each has there.
pub(super) fn announce_last<T: Exchange>(
    connection: &Connection<T>,
    members: Vec<(Entry, Option<Vec<u8>>)>,
) -> io::Result<Vec<Option<u64>>> {
    let mut numbers = Vec::with_capacity(members.len());
    for entry in last_of_each(members)? {
        numbers.push(entry.as_ref().map(|entry| entry.id));
        if let Some(entry) = entry {
            notify(connection, Frame::new(Message::Entry { entry }))?;
        }
    }
    notify(connection, Frame::new(Message::ManifestEnd))?;
    Ok(numbers)
}

#[cfg(test)]
#[path = "tests/repeated_names.rs"]
mod tests;
