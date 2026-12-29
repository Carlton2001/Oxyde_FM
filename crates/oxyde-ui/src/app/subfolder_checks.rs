//! What a tab asks about the folder it lists, once the list shows so that a large folder
//! does not wait: which subfolders hold a folder and show an arrow, which refuse the user's
//! writes, and which entries the user may not remove.
//!
//! A folder that keeps changing is listed again twice a second, and opening all its
//! subfolders costs far more than listing it. Those refreshes ask only about the subfolders
//! that are new, that the watcher named or that are listed with another date. A subfolder
//! can change without any of these: FAT keeps no such date, NTFS lists it late. So a
//! complete check follows them, spaced by what it costs, and comes last.
use super::OxydeApp;
use crate::workspace::TabState;
use gpui::*;
use oxyde_platform_api::models::FileEntry;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

/// Between two complete checks that no one asked for, at least this long...
const SPACING: Duration = Duration::from_secs(5);
/// ... and this many times what the last one took, up to `MAX_SPACING`: a drive that stopped
/// answering for a while left wrong arrows, and the time of a sleep counts.
const COST_FACTOR: u32 = 10;
const MAX_SPACING: Duration = Duration::from_secs(60);
/// Subfolders asked for write access before looking whether the check is still wanted.
const ASKED_AT_ONCE: usize = 64;
/// Before looking again whether an ejection ended.
const EJECTION_WAIT: Duration = Duration::from_millis(500);
/// Entries remembered between two checks. The dates and the next complete check make up for
/// the others.
const MAX_NAMED: usize = 4096;

/// The subfolders already asked about, as they were listed then. Their names are not kept:
/// the list has them.
#[derive(Default)]
struct Asked {
    hasher: RandomState,
    marks: HashSet<u64>,
}

impl Asked {
    /// Another folder of the same name has another mark, and so has one with new entries or
    /// permissions as far as a listing tells.
    fn mark(&self, folder: &FileEntry) -> u64 {
        self.hasher.hash_one((
            &folder.path,
            &folder.content_stamp,
            folder.created,
            folder.mode,
            folder.is_symlink,
        ))
    }
}

/// Stops the check it stands for once no tab waits for the answers.
struct Running(Arc<AtomicBool>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Where a tab stands in these questions. Its copies share what they cannot copy, as
/// moving a tab to another pane may go through one.
#[derive(Clone, Default)]
pub(crate) struct SubfolderChecks {
    folder: String,
    asked: Arc<Asked>,
    /// What the watcher named since the last check.
    named: Arc<HashSet<String>>,
    /// A complete check is wanted at the next listing, whatever the last one cost.
    demanded: bool,
    /// When the last complete check ended, and what it took.
    completed: Option<(Instant, Duration)>,
    running: Option<Arc<Running>>,
    /// The folder was listed again during the check.
    again: bool,
    /// Waits for the complete check that follows partial ones.
    due: Option<Arc<Task<()>>>,
}

/// What a new listing calls for.
#[derive(Debug, PartialEq)]
enum Step {
    Complete,
    /// Only the subfolders that are new or seem changed.
    Partial,
    /// Once the check in progress ends.
    Later,
}

impl SubfolderChecks {
    /// The next listing asks everything again: the watcher is not the one who wants it.
    pub(super) fn demand(&mut self) {
        self.demanded = true;
    }

    /// The watcher saw these entries change.
    pub(super) fn name(&mut self, entries: &HashSet<String>) {
        if !entries.is_empty() && self.named.len() < MAX_NAMED {
            Arc::make_mut(&mut self.named).extend(entries.iter().cloned());
        }
    }

    /// The folder may have come back with other contents. The answers stay until the next.
    fn restart(&mut self) {
        *self = Self {
            folder: std::mem::take(&mut self.folder),
            ..Default::default()
        };
    }

    /// When a complete check may run without being demanded; `None` before the first one.
    fn next_complete(&self) -> Option<Instant> {
        self.completed
            .map(|(ended, took)| ended + (took * COST_FACTOR).clamp(SPACING, MAX_SPACING))
    }

    fn step(&self, now: Instant) -> Step {
        if self.demanded {
            Step::Complete
        } else if self.running.is_some() {
            Step::Later
        } else if self.next_complete().is_none_or(|next| now >= next) {
            Step::Complete
        } else {
            Step::Partial
        }
    }

    /// Replaces the check in progress, if any, whose answers are then dropped.
    fn start(&mut self, complete: bool) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(Arc::new(Running(stop.clone())));
        self.again = false;
        self.named = Default::default();
        if complete {
            self.demanded = false;
            self.due = None;
        }
        stop
    }

    fn awaits(&self, stop: &Arc<AtomicBool>) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| Arc::ptr_eq(&running.0, stop))
    }

    /// Notes what the check in progress asked, `None` when it failed. Returns whether the
    /// folder was listed again meanwhile.
    fn finish(&mut self, asked: Option<Asked>, complete: Option<Duration>, now: Instant) -> bool {
        self.running = None;
        if asked.is_none() {
            // The next listing asks everything.
            self.completed = None;
        } else if let Some(took) = complete {
            self.completed = Some((now, took));
        }
        self.asked = Arc::new(asked.unwrap_or_default());
        std::mem::take(&mut self.again)
    }
}

/// What a partial check knows from the ones before.
struct Earlier {
    asked: Arc<Asked>,
    named: Arc<HashSet<String>>,
    denied: Arc<HashSet<String>>,
}

struct Questions {
    /// The subfolders to ask about.
    subfolders: Vec<String>,
    /// All the listed ones, once these have answered.
    asked: Asked,
    /// Those not asked again, known to refuse writes.
    denied: HashSet<String>,
}

impl Questions {
    /// Without `earlier`, the check is complete.
    fn of(files: &[FileEntry], earlier: Option<&Earlier>) -> Self {
        let mut questions = Self {
            subfolders: Vec::new(),
            asked: Asked {
                hasher: earlier
                    .map_or_else(RandomState::new, |earlier| earlier.asked.hasher.clone()),
                marks: HashSet::new(),
            },
            denied: HashSet::new(),
        };
        for folder in files.iter().filter(|file| file.is_dir) {
            let mark = questions.asked.mark(folder);
            questions.asked.marks.insert(mark);
            match earlier.filter(|earlier| {
                earlier.asked.marks.contains(&mark) && !earlier.named.contains(&folder.path)
            }) {
                None => questions.subfolders.push(folder.path.clone()),
                Some(earlier) if earlier.denied.contains(&folder.path) => {
                    questions.denied.insert(folder.path.clone());
                }
                Some(_) => {}
            }
        }
        questions
    }
}

impl TabState {
    /// Drops what was asked about the folder the tab leaves, and what it answered.
    pub(crate) fn forget_subfolders(&mut self) {
        self.subfolder_checks = Default::default();
        self.denied_subfolders = Default::default();
        self.reachable_subfolders = Default::default();
        self.undeletable_entries = Default::default();
    }
}

impl OxydeApp {
    /// Asks about the subfolders of the folder `tab_id` just listed.
    pub(super) fn check_subfolders(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let folder = tab.path.clone();
        // An archive's members have no permissions, and what a protocol lists is not opened.
        let asks = tab.archive_root.is_none() && !folder.contains("://");
        if !asks || tab.subfolder_checks.folder != folder {
            tab.forget_subfolders();
            tab.subfolder_checks.folder = folder.clone();
        }
        let server = oxyde_archive::commands::io::is_network_server(&folder);
        if server {
            // A server's shares take no paste until asked, nor when the question fails.
            let shares = tab.files.iter().filter(|file| file.is_dir);
            tab.denied_subfolders = Arc::new(shares.map(|file| file.path.clone()).collect());
            // A partial check would take these refusals for answers.
            tab.subfolder_checks.demand();
        }
        if !asks {
            return;
        }
        let now = Instant::now();
        let checks = &mut tab.subfolder_checks;
        let complete = match checks.step(now) {
            Step::Complete => true,
            Step::Partial => false,
            Step::Later => {
                checks.again = true;
                return;
            }
        };
        let earlier = (!complete).then(|| Earlier {
            asked: checks.asked.clone(),
            named: checks.named.clone(),
            denied: tab.denied_subfolders.clone(),
        });
        let stop = checks.start(complete);
        if let Some(next) = checks.next_complete().filter(|_| !complete) {
            if checks.due.is_none() {
                let wait = next.saturating_duration_since(now);
                checks.due = Some(Arc::new(complete_later(tab_id.to_owned(), wait, cx)));
            }
        }
        let reachable = match complete {
            true => Default::default(),
            false => tab.reachable_subfolders.clone(),
        };
        let files = tab.files.clone();
        let tab_id = tab_id.to_owned();
        cx.spawn(async move |this, cx| {
            let questions =
                tokio::task::spawn_blocking(move || Questions::of(&files, earlier.as_ref())).await;
            let mut asked = None;
            if let Ok(questions) = questions {
                let (mut arrows_cx, mut writes_cx) = (cx.clone(), cx.clone());
                // Shares, computers and shell places show no arrow.
                let lists = !server && std::path::Path::new(&folder).is_absolute();
                let arrows = async {
                    if questions.subfolders.is_empty() || !lists {
                        return true;
                    }
                    let (listed, subfolders) = (folder.clone(), questions.subfolders.clone());
                    let stopped = stop.clone();
                    let answer = tokio::task::spawn_blocking(move || {
                        oxyde_fs::commands::sidebar::subfolder_arrows(&listed, subfolders, &stopped)
                    });
                    let Ok(Ok(arrows)) = answer.await else {
                        return false;
                    };
                    let _ = this.update(&mut arrows_cx, |this, cx| {
                        if this.tab_checking(&tab_id, &folder, &stop).is_some()
                            && show_arrows(&mut this.folder_has_subdirs, arrows)
                        {
                            cx.notify();
                        }
                    });
                    true
                };
                let writes = async {
                    let (listed, subfolders) = (folder.clone(), questions.subfolders.clone());
                    let mut denied = questions.denied;
                    let stopped = stop.clone();
                    let answer = tokio::task::spawn_blocking(move || {
                        let platform = crate::platform::platform();
                        let folder = std::path::Path::new(&listed);
                        let mut reachable = HashSet::clone(&reachable);
                        for some in subfolders.chunks(ASKED_AT_ONCE) {
                            if stopped.load(Ordering::Relaxed) {
                                break;
                            }
                            let refused = platform.denied_subfolders(folder, some.to_vec());
                            reachable.extend(
                                refused
                                    .iter()
                                    .filter(|_| !server)
                                    .filter(|path| {
                                        let folder = std::path::Path::new(path);
                                        platform.administrator_reach(
                                            crate::platform::ProtectedChange::AddFile { folder },
                                        )
                                    })
                                    .cloned(),
                            );
                            denied.extend(refused);
                        }
                        let undeletable = platform.undeletable_entries(folder);
                        (
                            denied,
                            reachable,
                            undeletable.into_iter().collect::<HashSet<_>>(),
                        )
                    });
                    let Ok((denied, reachable, undeletable)) = answer.await else {
                        return false;
                    };
                    let _ = this.update(&mut writes_cx, |this, cx| {
                        let Some(tab) = this.tab_checking(&tab_id, &folder, &stop) else {
                            return;
                        };
                        if *tab.denied_subfolders != denied
                            || *tab.reachable_subfolders != reachable
                            || *tab.undeletable_entries != undeletable
                        {
                            tab.denied_subfolders = Arc::new(denied);
                            tab.reachable_subfolders = Arc::new(reachable);
                            tab.undeletable_entries = Arc::new(undeletable);
                            // The toolbar reflects the selection's actions.
                            cx.notify();
                        }
                    });
                    true
                };
                let (arrows, writes) = futures::join!(arrows, writes);
                asked = (arrows && writes).then_some(questions.asked);
            }
            let _ = this.update(cx, |this, cx| {
                let Some(tab) = this.tab_checking(&tab_id, &folder, &stop) else {
                    return;
                };
                let ended = Instant::now();
                let took = complete.then(|| ended.duration_since(now));
                if tab.subfolder_checks.finish(asked, took, ended) {
                    this.check_subfolders(&tab_id, cx);
                }
            });
        })
        .detach();
    }

    /// The tab still in `folder` and waiting for the check `stop` belongs to.
    fn tab_checking(
        &mut self,
        tab_id: &str,
        folder: &str,
        stop: &Arc<AtomicBool>,
    ) -> Option<&mut TabState> {
        self.tab_mut(tab_id)
            .filter(|tab| tab.path == folder && tab.subfolder_checks.awaits(stop))
    }

    /// Stops the checks in progress on the drive `root`, about to leave: a folder they open
    /// would keep it. They start again should it stay.
    pub(super) fn put_off_subfolder_checks_on(&mut self, root: &str, cx: &mut Context<Self>) {
        for workspace in self.workspaces_mut() {
            workspace.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    if tab.subfolder_checks.running.is_some()
                        && super::drive_watchers::path_on_drive(&tab.path, root)
                    {
                        tab.subfolder_checks.restart();
                        tab.subfolder_checks.due =
                            Some(Arc::new(complete_later(tab.id.clone(), EJECTION_WAIT, cx)));
                    }
                }
            });
        }
    }

    /// Tabs in the drives `roots`, gone for a moment or changed, ask everything again at
    /// their next listing.
    pub(super) fn recheck_subfolders_on(&mut self, roots: &[String]) {
        for workspace in self.workspaces_mut() {
            workspace.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    if roots
                        .iter()
                        .any(|root| super::drive_watchers::path_on_drive(&tab.path, root))
                    {
                        tab.subfolder_checks.restart();
                    }
                }
            });
        }
    }
}

/// Returns whether an arrow changed. The map is copied when a frame holds it, and grows only
/// with the folders that show one.
fn show_arrows(shown: &mut Arc<HashMap<String, bool>>, arrows: Vec<(String, bool)>) -> bool {
    let changed: Vec<_> = arrows
        .into_iter()
        .filter(|(path, arrow)| shown.get(path).copied().unwrap_or(false) != *arrow)
        .collect();
    if changed.is_empty() {
        return false;
    }
    let shown = Arc::make_mut(shown);
    for (path, arrow) in changed {
        if arrow {
            shown.insert(path, true);
        } else {
            shown.remove(&path);
        }
    }
    true
}

/// The complete check that follows partial ones, on the files listed by then.
fn complete_later(tab_id: String, mut wait: Duration, cx: &mut Context<OxydeApp>) -> Task<()> {
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(wait).await;
        let ejecting = this.update(cx, |this, cx| {
            // An open folder would keep the drive from leaving.
            if this.ejecting_drive {
                return true;
            }
            if let Some(tab) = this
                .tab_mut(&tab_id)
                .filter(|tab| tab.path == tab.subfolder_checks.folder)
            {
                tab.subfolder_checks.demand();
                this.check_subfolders(&tab_id, cx);
            }
            false
        });
        if !matches!(ejecting, Ok(true)) {
            return;
        }
        wait = EJECTION_WAIT;
    })
}

#[cfg(test)]
#[path = "subfolder_checks/tests/steps.rs"]
mod tests;
