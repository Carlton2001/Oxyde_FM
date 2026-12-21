//! Numbers added to names already taken in their folder.
use super::assessment::{folder_of, name_of};
use super::names;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::Path,
};

/// Files renamed together: their rows, with what follows the name they share.
pub struct Unit {
    pub stem: String,
    pub members: Vec<(usize, String)>,
}

/// A row renamed on its own.
pub fn single(row: usize, name: &str, directory: bool) -> Unit {
    let stem = names::split(name, directory, true).0;
    Unit {
        stem: stem.to_owned(),
        members: vec![(row, name[stem.len()..].to_owned())],
    }
}

/// The names a folder holds, and how its file system tells two names apart.
pub struct Taken<K> {
    pub key: K,
    pub names: Vec<OsString>,
}

/// Adds a number to the names already taken, in the order of the units. Names freed by
/// the batch itself are available. `sources` gives the path of each row's entry; `taken`
/// lists a folder from one of its entries, `None` when it cannot, and the folder keeps
/// its names then.
pub fn number_duplicates<K: Fn(&OsStr) -> OsString>(
    units: &mut [Unit],
    sources: &HashMap<usize, &Path>,
    mut taken: impl FnMut(&Path, &Path) -> Option<Taken<K>>,
) {
    let mut folders = BTreeMap::<&Path, Vec<usize>>::new();
    for (place, unit) in units.iter().enumerate() {
        let moves = unit.members.iter().any(|(row, suffix)| {
            let source = sources.get(row);
            source.is_some_and(|source| name_of(source) != format!("{}{suffix}", unit.stem))
        });
        let first = unit.members.first().and_then(|(row, _)| sources.get(row));
        if let Some(source) = first.filter(|_| moves && !unit.stem.is_empty()) {
            folders.entry(folder_of(source)).or_default().push(place);
        }
    }
    for (folder, moving) in folders {
        let members = moving.iter().flat_map(|place| &units[*place].members);
        let names: Vec<&Path> = members
            .filter_map(|(row, _)| sources.get(row).copied())
            .collect();
        let Some(Taken {
            key: rules,
            names: entries,
        }) = names.first().and_then(|source| taken(source, folder))
        else {
            continue;
        };
        let mut used: HashSet<_> = entries.iter().map(|name| rules(name)).collect();
        for source in names {
            used.remove(&rules(name_of(source).as_ref()));
        }
        let key = |stem: &str, suffix: &str| rules(format!("{stem}{suffix}").as_ref());
        let mut counters = HashMap::new();
        for place in moving {
            let unit = &mut units[place];
            let base = unit.stem.clone();
            let count = counters.entry(rules(base.as_ref())).or_insert(0u32);
            while unit
                .members
                .iter()
                .any(|(_, suffix)| used.contains(&key(&unit.stem, suffix)))
            {
                *count += 1;
                unit.stem = format!("{base} ({count})");
            }
            for (_, suffix) in &unit.members {
                used.insert(key(&unit.stem, suffix));
            }
        }
    }
}
