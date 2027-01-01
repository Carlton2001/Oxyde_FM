//! A deletion from the duplicates tab always leaves a copy: one that would take the last is
//! refused, whatever the confirmation preference.
use super::super::toasts::ToastKind;
use super::consulted::taken_by;
use super::{follow_renames, OxydeApp, TabState};
use crate::i18n::Message;
use gpui::{AsyncApp, Context};
use oxyde_core::models::error::LastCopyRefusal;
use oxyde_core::utils::path_text;
use oxyde_fs::models::HistoryManager;
use oxyde_fs::systems::file_ops::{EffectCheck, FileOperation, FileOperationManager, OpStatus};
use oxyde_platform_api::models::DuplicateContent;
use oxyde_search::commands::duplicates::{last_copies, FoundFile};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// Longest wait for the disks holding the copies.
const CHECK_DELAY: Duration = Duration::from_secs(30);

/// How long a check holds, from its beginning, for a deletion that starts at once.
const CHECK_HOLDS: Duration = Duration::from_secs(2);

/// The former and new names of the files of a duplicates tab, in the order they were renamed.
pub(super) type Renames = Arc<Mutex<Vec<(String, String)>>>;

/// Where a deletion from a duplicates tab comes from, for the check that precedes it to be
/// made again after any wait: a question, or a Retry.
#[derive(Clone)]
pub(crate) struct CopiesToKeep {
    tab: String,
    path: String,
    found: Arc<Vec<FoundFile>>,
    by_size: bool,
    by_name: bool,
    renames: Renames,
    /// When the check that let the deletion be queued began, and what had begun until then.
    checked: Option<(Instant, u64)>,
}

impl CopiesToKeep {
    /// `None` outside a duplicates tab.
    pub(crate) fn of(tab: &TabState) -> Option<Self> {
        let results = tab.shown_duplicates()?;
        Some(Self {
            tab: tab.id.clone(),
            path: tab.path.clone(),
            found: results.found()?.clone(),
            by_size: results.options.by_size,
            by_name: results.options.by_name,
            renames: results.renames.clone(),
            checked: None,
        })
    }

    /// The check `op`, which deletes `paths`, makes again before it does, after a pause and
    /// when another operation or an Undo begins: they, or other programs, may take the copies
    /// it counted on.
    pub(in crate::app) fn check_again(
        &self,
        paths: &[String],
        op: &FileOperation,
        operations: &Arc<FileOperationManager>,
        history: &Arc<HistoryManager>,
    ) -> EffectCheck {
        let copies = self.clone();
        let doomed: HashSet<String> = paths.iter().cloned().collect();
        let (cancel, itself) = (op.cancel_flag.clone(), op.id.clone());
        // The operation belongs to them.
        let operations = Arc::downgrade(operations);
        let others = {
            let (operations, history) = (operations.clone(), history.clone());
            move || {
                let operations = operations.upgrade();
                operations.map_or(0, |operations| begun(&operations, &history))
            }
        };
        let (history, known) = (history.clone(), others.clone());
        let ask = move || {
            // The deletion was itself queued since.
            let holds = |(checked, begun): (Instant, u64)| {
                checked.elapsed() < CHECK_HOLDS && known() <= begun + 1
            };
            if copies.checked.is_some_and(holds) {
                return Ok(());
            }
            // An Undo or a Redo is no operation of the list, and may take long.
            while history.is_taking() {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Operation cancelled".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let (copies, doomed) = (copies.clone(), doomed.clone());
            let (operations, itself) = (operations.clone(), itself.clone());
            let (tell, told) = mpsc::channel();
            let started = std::thread::Builder::new()
                .name("last-copies".into())
                .spawn(move || {
                    let Some(operations) = operations.upgrade() else {
                        return;
                    };
                    let others = under_way(&operations).filter(|op| op.id != itself);
                    let mut check = copies.against(taken_by(others));
                    let mut last = check.last_copies(&doomed);
                    if !last.is_empty() {
                        // Asked midway, those already deleted need no copy any more.
                        let doomed = doomed.into_iter().filter(|path| !is_gone(path)).collect();
                        last = check.last_copies(&doomed);
                    }
                    let _ = tell.send(last);
                });
            if let Err(error) = started {
                log::error!("Last copies not checked: {error}");
                return Err(LastCopyRefusal::NoAnswer.to_string());
            }
            let asked = Instant::now();
            loop {
                match told.recv_timeout(Duration::from_millis(50)) {
                    Ok(last) if last.is_empty() => return Ok(()),
                    Ok(last) => return Err(LastCopyRefusal::LastCopies(last).to_string()),
                    Err(mpsc::RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                        return Err("Operation cancelled".into());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) if asked.elapsed() < CHECK_DELAY => {}
                    Err(_) => {
                        log::warn!("Deletion refused: nothing tells which copies stay");
                        return Err(LastCopyRefusal::NoAnswer.to_string());
                    }
                }
            }
        };
        EffectCheck::new(ask, others)
    }

    /// The check of a deletion while others take `leaving`.
    fn against(self, leaving: HashSet<PathBuf>) -> LastCopyCheck {
        let mut found = self.found;
        let renames = self.renames.lock().unwrap_or_else(|e| e.into_inner());
        let renames = renames.clone();
        follow_renames(&mut found, &renames, self.by_name);
        LastCopyCheck {
            found,
            by_size: self.by_size,
            leaving,
            postponed: false,
        }
    }
}

/// Changes with each operation, Undo or Redo that begins.
fn begun(operations: &FileOperationManager, history: &HistoryManager) -> u64 {
    operations.times_queued() + history.times_taken()
}

fn is_gone(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// The operations that are not over.
fn under_way(operations: &FileOperationManager) -> impl Iterator<Item = FileOperation> {
    operations.list_operations().into_iter().filter(|op| {
        !matches!(
            op.status,
            OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
        )
    })
}

/// The files of deletions being checked, until they are queued or given up.
pub(crate) type CheckedDeletions = Vec<Weak<Vec<String>>>;

/// What a deletion from a duplicates tab is checked against.
pub(crate) struct LastCopyCheck {
    found: Arc<Vec<FoundFile>>,
    by_size: bool,
    /// Files another operation is deleting or moving: still there, but no copies to count on.
    leaving: HashSet<PathBuf>,
    /// An Undo or a Redo is under way: the deletion will wait for it, and check then.
    postponed: bool,
}

impl LastCopyCheck {
    /// The files deleting `doomed` would leave without a copy. Blocking.
    fn last_copies(&mut self, doomed: &HashSet<String>) -> Vec<String> {
        self.resolve_leaving();
        let found: Vec<FoundFile> = self
            .found
            .iter()
            .filter(|file| doomed.contains(&file.path) || !is_leaving(&file.path, &self.leaving))
            .cloned()
            .collect();
        last_copies(&found, doomed, self.by_size)
    }

    /// Adds the items leaving as the results name them: a drive letter, a junction or a link
    /// on the way gives a file several paths.
    fn resolve_leaving(&mut self) {
        let mut named: HashMap<&OsStr, Vec<&Path>> = HashMap::new();
        for path in &self.leaving {
            if let (Some(name), Some(folder)) = (path.file_name(), path.parent()) {
                named.entry(name).or_default().push(folder);
            }
        }
        if named.is_empty() {
            return;
        }
        // Only those that may hold a file found: another disk may not answer.
        let mut names: HashSet<&OsStr> = HashSet::new();
        for file in self.found.iter() {
            let path = path_text::decoded(Path::new(&file.path));
            names.extend(
                path.iter()
                    .filter_map(|name| Some(*named.get_key_value(name)?.0)),
            );
        }
        let mut folders: HashMap<&Path, Option<PathBuf>> = HashMap::new();
        let mut resolved = Vec::new();
        for name in names {
            for &folder in &named[name] {
                let place = folders
                    .entry(folder)
                    .or_insert_with(|| resolved_folder(folder));
                resolved.extend(place.as_ref().map(|folder| folder.join(name)));
            }
        }
        self.leaving.extend(resolved);
    }

    /// Why deleting `paths` is refused, `None` when a copy of each stays.
    pub(crate) async fn refusal(
        mut self,
        paths: &[String],
        cx: &AsyncApp,
    ) -> Option<LastCopyRefusal> {
        use futures::FutureExt;
        if self.postponed {
            return None;
        }
        let doomed: HashSet<String> = paths.iter().cloned().collect();
        let check = tokio::task::spawn_blocking(move || self.last_copies(&doomed));
        let delay = cx.background_executor().timer(CHECK_DELAY);
        futures::select_biased! {
            last = check.fuse() => match last {
                Ok(last) if last.is_empty() => None,
                Ok(last) => Some(LastCopyRefusal::LastCopies(last)),
                Err(error) => {
                    log::error!("Check of the last copies failed: {error}");
                    Some(LastCopyRefusal::NoAnswer)
                }
            },
            _ = delay.fuse() => {
                log::warn!("Deletion refused: the disks did not tell in time which copies stay");
                Some(LastCopyRefusal::NoAnswer)
            }
        }
    }
}

/// `folder` as a search for duplicates names it.
fn resolved_folder(folder: &Path) -> Option<PathBuf> {
    let folder = std::fs::canonicalize(folder).ok()?;
    Some(match folder.to_str() {
        Some(text) => path_text::without_verbatim_prefix(text).into(),
        None => folder,
    })
}

/// Whether an operation takes `path`, itself or with its folder.
pub(super) fn is_leaving(path: &str, leaving: &HashSet<PathBuf>) -> bool {
    !leaving.is_empty()
        && path_text::decoded(Path::new(path))
            .ancestors()
            .any(|ancestor| leaving.contains(ancestor))
}

impl OxydeApp {
    /// The check the deletion of `paths` goes through, as things are now.
    pub(crate) fn last_copy_check(
        &mut self,
        copies: &CopiesToKeep,
        paths: &[String],
    ) -> LastCopyCheck {
        // The same search may know more since: files renamed, contents compared. Another one,
        // or results that leave some of `paths` out, would say nothing of their copies. Nor
        // would a group not compared any more: a file brought back may be no copy.
        let asked: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let compared: HashSet<&str> = copies
            .found
            .iter()
            .filter(|file| {
                file.member.content != DuplicateContent::NotCompared
                    && asked.contains(file.path.as_str())
            })
            .map(|file| file.path.as_str())
            .collect();
        let now = self
            .workspaces_mut()
            .find_map(|state| state.find_tab_mut(&copies.tab))
            .and_then(|tab| tab.duplicates.as_ref())
            .filter(|results| results.path == copies.path)
            .and_then(|results| results.found())
            .filter(|found| {
                let known: HashSet<&str> = found
                    .iter()
                    .filter(|file| {
                        file.member.content != DuplicateContent::NotCompared
                            || !compared.contains(file.path.as_str())
                    })
                    .map(|file| file.path.as_str())
                    .collect();
                asked.is_subset(&known)
            });
        let found = now.unwrap_or(&copies.found).clone();
        let mut leaving = taken_by(under_way(&self.file_ops));
        // Neither those about to be queued, nor those checked at the same time.
        leaving.extend(self.viewer_deletions.values().flatten().cloned());
        for paths in self.deletions_checked.iter().filter_map(Weak::upgrade) {
            leaving.extend(paths.iter().map(|path| path_text::decode(path)));
        }
        LastCopyCheck {
            found,
            by_size: copies.by_size,
            leaving,
            postponed: self.history.is_taking(),
        }
    }

    /// Queues a deletion, unless it would take the last copy of a file of the duplicates tab
    /// it comes from: what the disks hold is read now, whatever was read before a question.
    pub(crate) fn queue_deletion(
        &mut self,
        paths: Vec<String>,
        permanent: bool,
        copies: Option<CopiesToKeep>,
        cx: &mut Context<Self>,
    ) {
        let Some(mut copies) = copies else {
            self.queue_trash_delete(paths, permanent, None, cx);
            return;
        };
        let window = self.reporting_window();
        let check = self.last_copy_check(&copies, &paths);
        // What is known now is what the deletion is checked against later.
        copies.found = check.found.clone();
        copies.checked =
            (!check.postponed).then(|| (Instant::now(), begun(&self.file_ops, &self.history)));
        let paths = Arc::new(paths);
        self.deletions_checked
            .retain(|paths| paths.strong_count() > 0);
        self.deletions_checked.push(Arc::downgrade(&paths));
        self.trash_delete_check_pending = true;
        cx.spawn(async move |this, cx| {
            let refusal = check.refusal(&paths, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.trash_delete_check_pending = false;
                this.reporting_from(window, |this| match refusal {
                    Some(refusal) => this.report_refusal(refusal, 0, cx),
                    None => this.queue_trash_delete(paths.to_vec(), permanent, Some(copies), cx),
                });
            });
        })
        .detach();
    }

    /// That a deletion is refused, once `deleted` files are.
    pub(crate) fn report_refusal(
        &mut self,
        refusal: LastCopyRefusal,
        deleted: usize,
        cx: &mut Context<Self>,
    ) {
        match refusal {
            LastCopyRefusal::LastCopies(paths) => {
                self.report_notice((Message::DuplicateLastCopy, paths.join("\n")), None)
            }
            LastCopyRefusal::NoAnswer => self.toast(
                ToastKind::Error,
                Message::DuplicateLastCopyUnknown,
                String::new(),
                0,
                cx,
            ),
        }
        if deleted > 0 {
            let stopped = Message::DuplicateDeletionStopped;
            self.toast(ToastKind::Warning, stopped, String::new(), deleted, cx);
        }
        cx.notify();
    }

    /// Queues the deletion of files dropped on the system's Recycle Bin from the tab
    /// `tab_id`, unless it would take a last copy.
    #[cfg(target_os = "windows")]
    pub(crate) fn delete_dropped(
        &mut self,
        paths: Vec<String>,
        tab_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let copies = tab_id
            .and_then(|id| self.tab_mut(id))
            .and_then(|tab| CopiesToKeep::of(tab));
        self.queue_deletion(paths, false, copies, cx);
    }
}

#[cfg(test)]
#[path = "tests/last_copy.rs"]
mod tests;
