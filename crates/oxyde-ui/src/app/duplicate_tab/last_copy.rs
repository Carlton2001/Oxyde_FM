//! A deletion from the duplicates tab always leaves a copy: one that would take the last is
//! refused, whatever the confirmation preference.
use super::super::toasts::ToastKind;
use super::consulted::taken_by;
use super::{OxydeApp, TabState};
use crate::i18n::Message;
use gpui::{AsyncApp, Context};
use oxyde_fs::systems::file_ops::OpStatus;
use oxyde_platform_api::models::DuplicateContent;
use oxyde_search::commands::duplicates::{last_copies, FoundFile};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

/// Longest wait for the disks holding the copies.
const CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

/// Where a deletion from a duplicates tab comes from, for the check that precedes it to be
/// made again after any wait: a question, or a Retry.
#[derive(Clone)]
pub(crate) struct CopiesToKeep {
    tab: String,
    path: String,
    found: Arc<Vec<FoundFile>>,
    by_size: bool,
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
        })
    }
}

/// The files of deletions being checked, until they are queued or given up.
pub(crate) type CheckedDeletions = Vec<Weak<Vec<String>>>;

/// What a deletion from a duplicates tab is checked against.
pub(crate) struct LastCopyCheck {
    found: Arc<Vec<FoundFile>>,
    by_size: bool,
    /// Files another operation is deleting or moving: still there, but no copies to count on.
    leaving: HashSet<PathBuf>,
}

pub(crate) enum Refusal {
    /// Files that would be left without a copy.
    LastCopies(Vec<String>),
    /// A disk did not say in time what would be left.
    NoAnswer,
}

impl LastCopyCheck {
    /// The files deleting `doomed` would leave without a copy. Blocking.
    fn last_copies(self, doomed: HashSet<String>) -> Vec<String> {
        let found: Vec<FoundFile> = self
            .found
            .iter()
            .filter(|file| doomed.contains(&file.path) || !is_leaving(&file.path, &self.leaving))
            .cloned()
            .collect();
        last_copies(&found, &doomed, self.by_size)
    }

    /// Why deleting `paths` is refused, `None` when a copy of each stays.
    pub(crate) async fn refusal(self, paths: &[String], cx: &AsyncApp) -> Option<Refusal> {
        use futures::FutureExt;
        let doomed: HashSet<String> = paths.iter().cloned().collect();
        let check = tokio::task::spawn_blocking(move || self.last_copies(doomed));
        let delay = cx.background_executor().timer(CHECK_DELAY);
        futures::select_biased! {
            last = check.fuse() => match last {
                Ok(last) if last.is_empty() => None,
                Ok(last) => Some(Refusal::LastCopies(last)),
                Err(error) => {
                    log::error!("Check of the last copies failed: {error}");
                    Some(Refusal::NoAnswer)
                }
            },
            _ = delay.fuse() => {
                log::warn!("Deletion refused: the disks did not tell in time which copies stay");
                Some(Refusal::NoAnswer)
            }
        }
    }
}

/// Whether an operation takes `path`, itself or with its folder.
pub(super) fn is_leaving(path: &str, leaving: &HashSet<PathBuf>) -> bool {
    !leaving.is_empty()
        && Path::new(path)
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
        let under_way = self.file_ops.list_operations().into_iter().filter(|op| {
            !matches!(
                op.status,
                OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
            )
        });
        let mut leaving = taken_by(under_way);
        // Neither those about to be queued, nor those checked at the same time.
        leaving.extend(self.viewer_deletions.values().flatten().cloned());
        for paths in self.deletions_checked.iter().filter_map(Weak::upgrade) {
            leaving.extend(paths.iter().map(PathBuf::from));
        }
        LastCopyCheck {
            found,
            by_size: copies.by_size,
            leaving,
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
        let Some(copies) = copies else {
            self.queue_trash_delete(paths, permanent, None, cx);
            return;
        };
        let window = self.reporting_window();
        let check = self.last_copy_check(&copies, &paths);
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
                    Some(refusal) => this.report_refusal(refusal, cx),
                    None => this.queue_trash_delete(paths.to_vec(), permanent, Some(copies), cx),
                });
            });
        })
        .detach();
    }

    pub(crate) fn report_refusal(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        match refusal {
            Refusal::LastCopies(paths) => {
                self.report_notice((Message::DuplicateLastCopy, paths.join("\n")), None)
            }
            Refusal::NoAnswer => self.toast(
                ToastKind::Error,
                Message::DuplicateLastCopyUnknown,
                String::new(),
                0,
                cx,
            ),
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
