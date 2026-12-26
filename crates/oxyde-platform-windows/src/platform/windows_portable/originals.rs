//! Whether an iPhone gives its photos and videos as they are, or converts them first. Its
//! setting only changes that when it is plugged in again.
use super::session::Item;
use super::worker;
use crate::utils::device_media;
use std::collections::HashMap;
use std::sync::Mutex;

/// By identifier, once the photos of the device told it. False too while they are looked at.
static KNOWN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

fn known<T>(read: impl FnOnce(&mut HashMap<String, bool>) -> T) -> T {
    let mut known = KNOWN.lock().unwrap_or_else(|lock| lock.into_inner());
    read(known.get_or_insert_default())
}

pub(super) fn given(id: &str) -> bool {
    known(|known| known.get(id).copied().unwrap_or_default())
}

pub(super) fn forget_except(present: &[String]) {
    known(|known| known.retain(|id, _| present.contains(id)));
}

/// Looks at the `items` just listed in the folder `folders` leads to, then, without making
/// the listing wait, at the folders beside it, from the latest: `202612__`.
pub(super) fn learn(id: String, folders: Vec<String>, items: &[Item]) {
    if given(&id) || items.iter().all(|item| item.is_dir) {
        return;
    }
    if items
        .iter()
        .any(|item| device_media::is_original(&item.name))
    {
        known(|known| known.insert(id, true));
        return;
    }
    // Once for each time it is plugged in.
    if known(|known| known.insert(id.clone(), false)).is_some() {
        return;
    }
    std::thread::spawn(move || {
        let Some((_, parent)) = folders.split_last() else {
            return;
        };
        let list = |folders: Vec<String>| {
            worker::list(id.clone(), folders, Default::default()).unwrap_or_else(|error| {
                log::debug!("Photos of an iPhone not listed: {error}");
                Vec::new()
            })
        };
        let mut months: Vec<String> = list(parent.to_vec())
            .into_iter()
            .filter(|item| item.is_dir)
            .map(|item| item.name)
            .collect();
        months.sort_unstable_by(|left, right| right.cmp(left));
        let names = months.into_iter().map(|month| {
            let folder = parent.iter().cloned().chain([month]).collect();
            list(folder).into_iter().map(|item| item.name).collect()
        });
        let found = device_media::gives_originals(names);
        log::debug!("The iPhone gives its originals: {found}");
        // Unplugged meanwhile, it may come back set otherwise.
        known(|known| {
            if let Some(given) = known.get_mut(&id) {
                *given |= found;
            }
        });
    });
}
