//! The order of the renames of one folder, or what prevents them.
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};

/// Indices are places in the proposed changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    MissingSource(usize),
    AmbiguousSource(usize),
    /// Both ask for the same name.
    DuplicateTarget(usize, usize),
    Occupied(usize),
    CaseOnly(usize),
    Cycle(usize),
}

/// What stops a whole folder, or one of its rows.
#[derive(Clone, Debug)]
pub enum Refusal {
    Folder(String),
    /// The file system cannot rename without risking to replace a file.
    Unprotected,
    Conflict(Conflict),
}

/// Return indices into the proposed changes for one parent directory, or every conflict.
/// `key` normalizes a name as the folder's file system compares names. The listing
/// includes unchecked and unchanged entries. Only use this order after revalidating
/// identities and enforcing no-replace at publication.
pub fn directory_order<'a>(
    key: impl Fn(&OsStr) -> OsString,
    listing: impl IntoIterator<Item = &'a OsStr>,
    changes: &[(&str, &str)],
) -> Result<Vec<usize>, Vec<Conflict>> {
    let mut occupied = HashMap::new();
    let mut ambiguous = HashSet::new();
    for name in listing {
        let normalized = key(name);
        if occupied.insert(normalized.clone(), name).is_some() {
            ambiguous.insert(normalized);
        }
    }
    let mut conflicts = Vec::new();
    let mut blocked = vec![false; changes.len()];
    let mut block = |conflict, rows: &[usize]| {
        conflicts.push(conflict);
        for row in rows {
            blocked[*row] = true;
        }
    };
    let mut moving = HashMap::new();
    let mut targets = HashMap::new();
    for (i, &(source, target)) in changes.iter().enumerate() {
        let from = key(source.as_ref());
        if ambiguous.contains(&from) {
            block(Conflict::AmbiguousSource(i), &[i]);
            continue;
        }
        if occupied.get(&from).copied() != Some(OsStr::new(source)) {
            block(Conflict::MissingSource(i), &[i]);
            continue;
        }
        if source == target {
            continue;
        }
        let to = key(target.as_ref());
        if from == to && !cfg!(windows) {
            block(Conflict::CaseOnly(i), &[i]);
        }
        if moving.contains_key(&from) {
            block(Conflict::AmbiguousSource(i), &[i]);
            continue;
        }
        moving.insert(from, i);
        match targets.get(&to) {
            Some(&other) => block(Conflict::DuplicateTarget(other, i), &[other, i]),
            None => {
                targets.insert(to, i);
            }
        }
    }

    // A source waits for at most one change: those asking for the same name are blocked.
    // Start at free destinations and walk backwards without recursive calls.
    let mut waiting = vec![None; changes.len()];
    let mut order = Vec::with_capacity(moving.len());
    for (i, &(source, target)) in changes.iter().enumerate() {
        if source == target {
            continue;
        }
        if blocked[i] {
            order.push(i);
            continue;
        }
        let to = key(target.as_ref());
        match moving.get(&to) {
            Some(&prior) if prior != i => waiting[prior] = Some(i),
            Some(_) => order.push(i),
            None => {
                if occupied.contains_key(&to) {
                    conflicts.push(Conflict::Occupied(i));
                }
                order.push(i);
            }
        }
    }
    let mut cursor = 0;
    while cursor < order.len() {
        if let Some(next) = waiting[order[cursor]].take() {
            order.push(next);
        }
        cursor += 1;
    }
    // Whatever was not reached from a free or blocked name waits for itself.
    conflicts.extend(waiting.into_iter().flatten().map(Conflict::Cycle));
    if conflicts.is_empty() {
        Ok(order)
    } else {
        Err(conflicts)
    }
}

#[cfg(test)]
#[path = "tests/conflicts.rs"]
mod tests;
