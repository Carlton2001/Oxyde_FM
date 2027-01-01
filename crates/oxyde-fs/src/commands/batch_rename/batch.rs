//! The preview of a whole list: the entries are opened and their fields read here, then
//! named and checked by the assessment. Runs off the UI thread; nothing is written.
use super::execution::{prepare, taken};
use super::{
    assess, steps, Assessment, Change, Entry, Field, Media, Progress, Request, Source, Step,
};
use crate::systems::path_parents::SharedParents;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, PoisonError,
    },
};

/// Files opened, or workers run, at the same time.
const READERS: usize = 4;

pub type Evaluation = Assessment<Change>;

/// Entries already opened and fields already read: an edit of the rules reads nothing
/// again, and a reading that was stopped goes on from where it was.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<PathBuf, Entry<Source>>>);

impl Cache {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Entry<Source>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The files changed outside: everything is read again.
    pub fn clear(&self) {
        self.entries().clear();
    }

    fn of(&self, paths: &[PathBuf]) -> Vec<Option<Entry<Source>>> {
        let entries = self.entries();
        paths
            .iter()
            .map(|path| entries.get(path).cloned())
            .collect()
    }
}

/// Runs `work` on each item with a few threads, until the reading is stopped. `state` makes
/// what a thread keeps from one item to the next.
fn parallel<T: Sync, S>(
    items: &[T],
    progress: &Progress,
    state: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, &T) + Sync,
) {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut state = state();
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            if progress.cancelled() {
                return;
            }
            work(&mut state, item);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..READERS.min(items.len()) {
            scope.spawn(run);
        }
        run();
    });
}

/// `None` when stopped; what was read stays in the cache. `read` gives the fields of a
/// regular file's content.
pub fn evaluate(
    request: &Request,
    cache: &Cache,
    progress: &Progress,
    read: &(dyn Fn(&Path) -> Media + Sync),
) -> Option<Evaluation> {
    let refused = capture(request, cache, progress);
    let fields = request.recipe.fields();
    read_contents(request, &fields, cache, progress, read);
    if progress.cancelled() {
        return None;
    }
    let entries = cache.of(&request.paths);
    let sample = request.sample.as_ref().and_then(|sample| {
        let mut found = cache.of(std::slice::from_ref(sample));
        found.pop().flatten()
    });
    Some(assess(
        request,
        &entries,
        sample.as_ref(),
        &refused,
        taken,
        prepare,
    ))
}

/// Opens the entries not known yet, and gives the reasons of those that refuse.
fn capture(request: &Request, cache: &Cache, progress: &Progress) -> HashMap<PathBuf, String> {
    let missing: Vec<&PathBuf> = {
        let entries = cache.entries();
        let unknown = |path: &&PathBuf| !entries.contains_key(*path);
        request.paths.iter().filter(unknown).collect()
    };
    let refused = Mutex::new(HashMap::new());
    parallel(
        &missing,
        progress,
        SharedParents::reading,
        |folder, path| {
            let path: &PathBuf = path;
            match Source::capture_in(path.clone(), folder) {
                Ok(source) => {
                    let entry = Entry {
                        source: Arc::new(source),
                        media: None,
                    };
                    cache.entries().insert(path.clone(), entry);
                }
                Err(error) => {
                    let mut refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
                    refused.insert(path.clone(), error.to_string());
                }
            }
        },
    );
    refused.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Opens the files whose content the recipe, or the sample, needs.
fn read_contents(
    request: &Request,
    fields: &[Field],
    cache: &Cache,
    progress: &Progress,
    read: &(dyn Fn(&Path) -> Media + Sync),
) {
    let wanted = fields.iter().any(|field| !field.is_system());
    let unread: Vec<(&PathBuf, Arc<Source>)> = {
        let entries = cache.entries();
        let paths = request.paths.iter();
        let paths = paths.filter(|path| wanted && !request.excluded.contains(*path));
        let mut seen = HashSet::new();
        let all = request.sample.iter().chain(paths);
        all.filter(|path| seen.insert(*path))
            .filter_map(|path| {
                let entry = entries.get(path).filter(|entry| entry.media.is_none())?;
                Some((path, entry.source.clone()))
            })
            .collect()
    };
    // The sample alone is no wait worth showing.
    if wanted {
        progress.start(unread.len());
    }
    parallel(
        &unread,
        progress,
        || (),
        |(), (path, source)| {
            // A link is renamed itself: its target is neither followed nor read.
            let media = if source.regular {
                read(path)
            } else {
                Media::Unsupported
            };
            if let Some(entry) = cache.entries().get_mut(*path) {
                entry.media = Some(Arc::new(media));
            }
            progress.advance();
        },
    );
}

/// How the rules made one row's name, for the request the evaluation answers.
pub fn explain(request: &Request, cache: &Cache, result: &Evaluation, row: usize) -> Vec<Step> {
    steps(request, &cache.of(&request.paths), result, row)
}

#[cfg(test)]
#[path = "tests/batch.rs"]
mod tests;
