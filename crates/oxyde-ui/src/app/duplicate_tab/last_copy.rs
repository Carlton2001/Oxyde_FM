//! A deletion from the duplicates tab always leaves a copy: one that would take the last is
//! refused, whatever the confirmation preference.
use super::super::toasts::ToastKind;
use super::{OxydeApp, TabState};
use crate::i18n::Message;
use gpui::{AsyncApp, Context};
use oxyde_fs::systems::file_ops::{FileOpType, OpStatus};
use oxyde_search::commands::duplicates::{last_copies, FoundFile};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Longest wait for the disks holding the copies.
const CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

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

/// Whether an operation under way takes `path`, itself or with its folder.
fn is_leaving(path: &str, leaving: &HashSet<PathBuf>) -> bool {
    !leaving.is_empty()
        && Path::new(path)
            .ancestors()
            .any(|ancestor| leaving.contains(ancestor))
}

impl TabState {
    fn found_duplicates(&self) -> Option<(Arc<Vec<super::FoundFile>>, bool)> {
        let results = self.shown_duplicates()?;
        Some((results.found()?.clone(), results.options.by_size))
    }
}

impl OxydeApp {
    /// The check a deletion from `tab` goes through; `None` outside a duplicates tab.
    pub(crate) fn last_copy_check(&self, tab: &TabState) -> Option<LastCopyCheck> {
        let (found, by_size) = tab.found_duplicates()?;
        let leaving = self
            .file_ops
            .list_operations()
            .into_iter()
            .filter(|op| {
                matches!(
                    op.op_type,
                    FileOpType::Delete | FileOpType::Trash | FileOpType::Move
                ) && !matches!(
                    op.status,
                    OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
                )
            })
            .flat_map(|op| op.sources)
            .collect();
        Some(LastCopyCheck {
            found,
            by_size,
            leaving,
        })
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
        let check = tab_id
            .and_then(|id| self.tab_mut(id).cloned())
            .and_then(|tab| self.last_copy_check(&tab));
        let Some(check) = check else {
            self.queue_trash_delete(paths, false, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let refusal = check.refusal(&paths, cx).await;
            let _ = this.update(cx, |this, cx| match refusal {
                Some(refusal) => this.report_refusal(refusal, cx),
                None => this.queue_trash_delete(paths, false, cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/last_copy.rs"]
mod tests;
