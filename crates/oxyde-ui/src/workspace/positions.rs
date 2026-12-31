//! Where each path stands in the shown list: a few selected files are found among many without
//! reading the whole list at each key or click.
use super::TabState;
use oxyde_platform_api::models::FileEntry;
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;
use std::sync::{Arc, Weak};

pub(super) struct Positions {
    /// The list read, not kept alive: one changed or replaced since is read again.
    files: Weak<Vec<FileEntry>>,
    hasher: RandomState,
    by_hash: HashMap<u64, usize>,
    /// Whether no two entries share a path, nor a hash.
    distinct: bool,
}

impl Positions {
    fn of(files: &Arc<Vec<FileEntry>>) -> Self {
        let hasher = RandomState::new();
        let mut by_hash = HashMap::with_capacity(files.len());
        for (index, file) in files.iter().enumerate() {
            by_hash
                .entry(hasher.hash_one(file.path.as_str()))
                .or_insert(index);
        }
        Self {
            files: Arc::downgrade(files),
            hasher,
            distinct: by_hash.len() == files.len(),
            by_hash,
        }
    }

    fn find(&self, files: &[FileEntry], path: &str) -> Option<usize> {
        let index = *self.by_hash.get(&self.hasher.hash_one(path))?;
        if files[index].path == path {
            return Some(index);
        }
        files.iter().position(|file| file.path == path)
    }
}

impl TabState {
    /// The positions of the list shown now.
    fn positions(&self) -> Rc<Positions> {
        let files = &self.cached_filtered_files;
        let mut cache = self.position_cache.borrow_mut();
        if let Some(positions) = cache.as_ref().filter(|positions| {
            let read = positions.files.upgrade();
            read.is_some_and(|read| Arc::ptr_eq(&read, files))
        }) {
            return positions.clone();
        }
        cache.insert(Rc::new(Positions::of(files))).clone()
    }

    /// The first position of `path` among the shown files.
    pub(crate) fn position_of(&self, path: &str) -> Option<usize> {
        self.positions().find(&self.cached_filtered_files, path)
    }

    /// The selected files the list shows, in its order.
    pub(super) fn shown_selection(&self) -> Vec<&FileEntry> {
        let (files, selected) = (&self.cached_filtered_files, &self.selected_paths);
        if selected.is_empty() {
            return Vec::new();
        }
        // Few among many are looked up; otherwise reading the list costs no more.
        if selected.len() < files.len() / 8 {
            let positions = self.positions();
            if positions.distinct {
                let mut found: Vec<_> = selected
                    .iter()
                    .filter_map(|path| positions.find(files, path))
                    .collect();
                found.sort_unstable();
                return found.into_iter().map(|index| &files[index]).collect();
            }
        }
        files
            .iter()
            .filter(|file| selected.contains(&file.path))
            .collect()
    }
}

#[cfg(test)]
#[path = "positions/tests/lookups.rs"]
mod tests;
