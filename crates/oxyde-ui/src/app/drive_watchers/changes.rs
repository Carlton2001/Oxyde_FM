use crate::paths::paths_match;
use notify::{
    event::{ModifyKind, RenameMode},
    Config, Event, EventKind, EventKindMask, PollWatcher, RecommendedWatcher, RecursiveMode,
    Watcher,
};
use oxyde_core::utils::path_text::{decode, encode};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// Changes only, without following links. Reading a folder is not reported: neither
/// Oxyde's own listings and size scans, nor the reads that install a recursive inotify
/// watch, which used to overflow the kernel queue on a large tree.
fn config() -> Config {
    Config::default()
        .with_follow_symlinks(false)
        .with_event_kinds(EventKindMask::CORE)
}

/// notify reports an unmount as the removal of the watched folder. The drive surveys
/// decide whether its tabs leave it, after a grace that survives a quick remount
/// (`absences.rs`).
fn unmounted(result: &notify::Result<Event>) -> bool {
    matches!(result, Ok(event) if event.info() == Some("unmount"))
}

pub type WatcherChanges = Arc<Mutex<HashMap<String, DirectoryChanges>>>;

pub(in crate::app) enum SizeChanges {
    None,
    All,
    Children(HashSet<String>),
}

/// Consume only size invalidations; listing work remains queued for every tab.
pub(in crate::app) fn take_size_changes(changes: &WatcherChanges, root: &str) -> SizeChanges {
    let Ok(mut queue) = changes.lock() else {
        return SizeChanges::All;
    };
    let Some(change) = queue.get_mut(root) else {
        return SizeChanges::None;
    };
    let all = std::mem::take(&mut change.all_sizes);
    let children = std::mem::take(&mut change.children);
    if !change.listing {
        queue.remove(root);
    }
    if all {
        SizeChanges::All
    } else if children.is_empty() {
        SizeChanges::None
    } else {
        SizeChanges::Children(children)
    }
}

/// Whether a change still queued for `root` touches the size of its subfolder `child`. The
/// queue is left as it is.
pub(in crate::app) fn size_change_queued(
    changes: &WatcherChanges,
    root: &str,
    child: &str,
) -> bool {
    let Ok(queue) = changes.lock() else {
        return true;
    };
    queue.get(root).is_some_and(|change| {
        change.all_sizes || change.children.iter().any(|path| paths_match(path, child))
    })
}

/// Bounded per-root accumulation, even if millions of descendants change.
#[derive(Default)]
pub struct DirectoryChanges {
    pub(super) listing: bool,
    pub(super) all_sizes: bool,
    pub(super) children: HashSet<String>,
    /// The watched folder itself was removed or renamed: its watch follows it no longer.
    pub(super) root_gone: bool,
}

impl DirectoryChanges {
    /// Whether something in the folder itself changed, not only deeper.
    pub(in crate::app) fn is_listing(&self) -> bool {
        self.listing
    }

    /// The subfolders and files the changes named, `None` when any may have changed.
    pub(in crate::app) fn named_children(&self) -> Option<HashSet<String>> {
        (!self.all_sizes).then(|| self.children.clone())
    }

    pub(super) fn rescan(&mut self) {
        self.listing = true;
        self.all_sizes = true;
        self.children.clear();
    }

    #[cfg(test)]
    fn record(&mut self, root: &str, event: &Event) {
        self.apply(Observed::of(root, event));
    }

    fn apply(&mut self, observed: Observed) {
        self.root_gone |= observed.root_gone;
        if observed.rescan {
            self.rescan();
            return;
        }
        self.listing |= observed.listing;
        for child in observed.children {
            if self.all_sizes {
                break;
            }
            self.children.insert(child);
            if self.children.len() > 256 {
                self.all_sizes = true;
                self.children.clear();
            }
        }
    }
}

/// What one event changes under its root, worked out before the shared queue
/// is locked: other watchers' callbacks do not wait on these comparisons.
struct Observed {
    rescan: bool,
    listing: bool,
    children: Vec<String>,
    root_gone: bool,
}

impl Observed {
    fn of(root: &str, event: &Event) -> Self {
        let mut observed = Self {
            rescan: false,
            listing: false,
            children: Vec::new(),
            root_gone: false,
        };
        if event.need_rescan() || event.paths.is_empty() {
            observed.rescan = true;
            return observed;
        }
        for path in &event.paths {
            if paths_match(&encode(path), root) {
                // A rename names its source first: only that one left.
                observed.root_gone = matches!(
                    event.kind,
                    EventKind::Remove(_)
                        | EventKind::Modify(ModifyKind::Name(RenameMode::From | RenameMode::Both))
                ) && event.paths.first() == Some(path);
                observed.rescan = true;
                return observed;
            }
            // Compare whole ancestors, including Windows case/separator aliases.
            // This requires no metadata and also handles deleted/renamed paths.
            let child = path.ancestors().find(|ancestor| {
                ancestor
                    .parent()
                    .is_some_and(|parent| paths_match(&encode(parent), root))
            });
            let Some(child) = child else {
                observed.rescan = true;
                return observed;
            };
            if child == path {
                observed.listing = true;
            }
            observed.children.push(encode(child));
        }
        observed
    }
}

#[cfg(target_os = "linux")]
mod shared;

enum Backend {
    Own(Box<dyn Watcher + Send>),
    /// Emptied once released.
    #[cfg(target_os = "linux")]
    Shared(Option<shared::Registration>),
}

pub struct DirectoryWatcher {
    pub(super) polling: bool,
    pub(super) recursive: bool,
    backend: Backend,
    failed: Arc<AtomicBool>,
}

impl DirectoryWatcher {
    /// `polled_volume` names the volume of a folder whose changes are polled.
    pub(super) fn create(
        path: &str,
        polled_volume: Option<&str>,
        recursive: bool,
        changes: WatcherChanges,
    ) -> notify::Result<Self> {
        let polling = polled_volume.is_some();
        // Recursive polling walks the whole subtree: do not repeat that every
        // two seconds on removable or unidentified storage.
        let interval = std::time::Duration::from_secs(if recursive { 30 } else { 2 });
        #[cfg(target_os = "linux")]
        if !recursive {
            let kind = match polled_volume {
                Some(volume) => shared::Kind::Poll {
                    interval,
                    volume: volume.to_owned(),
                },
                None => shared::Kind::Inotify,
            };
            if let Some(registration) = shared::watch(path, kind, changes.clone())? {
                return Ok(Self {
                    polling,
                    recursive,
                    backend: Backend::Shared(Some(registration)),
                    failed: Arc::new(AtomicBool::new(false)),
                });
            }
        }
        Self::with_poll_interval(path, polling, recursive, changes, interval)
    }

    fn with_poll_interval(
        path: &str,
        polling: bool,
        recursive: bool,
        changes: WatcherChanges,
        interval: std::time::Duration,
    ) -> notify::Result<Self> {
        let watched_path = path.to_owned();
        let failed = Arc::new(AtomicBool::new(false));
        let callback_failed = failed.clone();
        let callback = move |result: notify::Result<Event>| {
            if result.is_err() {
                callback_failed.store(true, Ordering::Relaxed);
            }
            if unmounted(&result) {
                return;
            }
            let observed = match result {
                Ok(event) => Some(Observed::of(&watched_path, &event)),
                Err(error) => {
                    log::warn!("Directory watcher for {watched_path}: {error}");
                    None
                }
            };
            if let Ok(mut queue) = changes.lock() {
                let change = queue.entry(watched_path.clone()).or_default();
                match observed {
                    Some(observed) => change.apply(observed),
                    None => change.rescan(),
                }
            }
        };
        // USB polling retains snapshots, not open directory handles. Recursive
        // snapshots are enabled only for locations with live folder sizes.
        let config = config();
        let mut watcher: Box<dyn Watcher + Send> = if polling {
            Box::new(PollWatcher::new(
                callback,
                config.with_poll_interval(interval),
            )?)
        } else {
            Box::new(RecommendedWatcher::new(callback, config)?)
        };
        watcher.watch(
            &decode(path),
            if recursive {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            },
        )?;
        Ok(Self {
            polling,
            recursive,
            backend: Backend::Own(watcher),
            failed,
        })
    }

    /// Whether the system reports the changes: not a polled folder, nor a watch that failed.
    pub(in crate::app) fn reports_changes(&self) -> bool {
        !self.polling && !self.failed.load(Ordering::Relaxed)
    }

    pub(in crate::app) fn reliable_size_events(&self) -> bool {
        self.recursive && self.reports_changes()
    }

    pub(in crate::app) fn release(mut self, path: &str) -> Result<(), String> {
        // Linux also has a shared backend; Windows only owns its watcher.
        #[cfg_attr(
            not(target_os = "linux"),
            allow(clippy::infallible_destructuring_match)
        )]
        let watcher = match &mut self.backend {
            Backend::Own(watcher) => watcher,
            #[cfg(target_os = "linux")]
            Backend::Shared(registration) => {
                return registration.take().map_or(Ok(()), shared::release)
            }
        };
        // A failed unwatch must not skip the barrier below: the watcher is dropped anyway.
        let unwatched = watcher
            .unwatch(&decode(path))
            .map_err(|error| error.to_string());
        // The configure reply is a FIFO barrier for Windows' queued unwatch.
        let configured = watcher
            .configure(Config::default())
            .map(|_| ())
            .map_err(|error| error.to_string());
        unwatched.and(configured)
    }
}

#[cfg(target_os = "linux")]
impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        // An own watcher stops with its instance; a shared watch has to be removed.
        if let Backend::Shared(registration) = &mut self.backend {
            if let Some(registration) = registration.take() {
                let _ = shared::release(registration);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/changes.rs"]
mod tests;
