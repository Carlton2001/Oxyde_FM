//! Comparing the contents of one group, asked from its header: names and sizes alone only
//! suggest that files are the same.
use super::super::search::SearchCancellation;
use super::super::toasts::ToastKind;
use super::navigation_bar::left_out;
use super::{DuplicateResults, OxydeApp, Stage, TabState};
use crate::i18n::{I18nContext, Message};
use gpui::Context;
use oxyde_platform_api::models::DuplicateContent;
use oxyde_search::commands::duplicates::{add_missed, compare_contents, Comparison, FoundFile};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// One group is read at a time: several at once would only make a disk seek between them.
static COMPARISONS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

impl DuplicateResults {
    /// The files of a group nothing is known of yet.
    fn to_compare(&self, group: u32) -> Vec<FoundFile> {
        self.found()
            .into_iter()
            .flat_map(|files| files.iter())
            .filter(|file| {
                file.member.group == group && file.member.content == DuplicateContent::NotCompared
            })
            .cloned()
            .collect()
    }

    /// Puts what a comparison found of `group` in place of what was known, the files `gone`
    /// by then kept aside.
    fn compared(&mut self, group: u32, compared: Vec<FoundFile>, gone: Vec<FoundFile>) {
        if let Stage::Found { files, .. } = &mut self.stage {
            let mut known: Vec<FoundFile> = files
                .iter()
                .filter(|file| file.member.group != group)
                .cloned()
                .collect();
            known.extend(compared);
            *files = Arc::new(known);
            self.missed.extend(gone);
        }
    }

    /// The files `back` in their place, that the comparison of their group missed: it says
    /// nothing of the group any more. Whether there was one.
    pub(super) fn bring_back(&mut self, back: Vec<FoundFile>) -> bool {
        let Stage::Found { files, .. } = &mut self.stage else {
            return false;
        };
        if back.is_empty() {
            return false;
        }
        self.missed
            .retain(|missed| back.iter().all(|file| file.path != missed.path));
        add_missed(Arc::make_mut(files), back, self.options.by_size);
        true
    }
}

impl TabState {
    /// The groups being compared in the results shown.
    pub(crate) fn compared_groups(&self) -> HashSet<u32> {
        self.shown_duplicates()
            .map(|results| results.comparing.keys().copied().collect())
            .unwrap_or_default()
    }
}

impl OxydeApp {
    /// Compares the contents of `group` in the active tab of `pane_id`, or stops it.
    pub(crate) fn toggle_duplicate_comparison(
        &mut self,
        pane_id: &str,
        group: u32,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .map(|pane| pane.active_tab_mut())
        else {
            return;
        };
        let id = tab.id.clone();
        let Some(results) = tab.shown_duplicates_mut() else {
            return;
        };
        // The token cancels when dropped.
        if results.comparing.remove(&group).is_some() {
            return;
        }
        let files = results.to_compare(group);
        if files.is_empty() {
            return;
        }
        let token = Arc::new(AtomicBool::new(false));
        results
            .comparing
            .insert(group, Arc::new(SearchCancellation(token.clone())));
        cx.spawn(async move |_, cx| {
            let comparison = {
                let Ok(_permit) = COMPARISONS.acquire().await else {
                    return;
                };
                let token = token.clone();
                tokio::task::spawn_blocking(move || compare_contents(&files, &token)).await
            };
            handle.update(cx, |this, cx| {
                let Some(results) = this.tab_mut(&id).and_then(|tab| tab.duplicates.as_mut())
                else {
                    return;
                };
                if token.load(Ordering::Relaxed)
                    || results
                        .comparing
                        .get(&group)
                        .is_none_or(|current| !Arc::ptr_eq(&current.0, &token))
                {
                    return;
                }
                results.comparing.remove(&group);
                let failure = match comparison {
                    Ok(Comparison::Done { compared, gone }) => {
                        results.compared(group, compared, gone);
                        this.check_duplicates(&id, cx);
                        None
                    }
                    Ok(Comparison::Unreadable(files)) => {
                        Some(left_out(Message::DuplicateUnreadable, files, cx.i18n()).to_string())
                    }
                    Ok(Comparison::OnlineOnly(files)) => {
                        Some(left_out(Message::DuplicateOnlineOnly, files, cx.i18n()).to_string())
                    }
                    Ok(Comparison::Cancelled) => None,
                    Err(error) => {
                        log::error!("Comparison of duplicates failed: {error}");
                        Some(String::new())
                    }
                };
                if let Some(detail) = failure {
                    this.toast(
                        ToastKind::Error,
                        Message::DuplicateCompareFailed,
                        detail,
                        0,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/comparison.rs"]
mod tests;
