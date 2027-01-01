//! Comparing the contents of one group, asked from its header: names and sizes alone only
//! suggest that files are the same.
use super::super::search::SearchCancellation;
use super::super::toasts::ToastKind;
use super::navigation_bar::left_out;
use super::{DuplicateResults, OxydeApp, Stage, TabState};
use crate::i18n::{I18nContext, Message};
use gpui::Context;
use oxyde_platform_api::models::DuplicateContent;
use oxyde_search::commands::duplicates::{compare_contents, Comparison, FoundFile};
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

    /// Puts what a comparison of the files `asked` found of `group` in place of what was
    /// known. Kept aside: the files `gone` by then, and those `asked` leaves out, renamed or
    /// brought back since.
    fn compared(
        &mut self,
        group: u32,
        asked: &[FoundFile],
        compared: Vec<FoundFile>,
        gone: Vec<FoundFile>,
    ) {
        if let Stage::Found { files, .. } = &mut self.stage {
            let asked: HashSet<String> = asked.iter().map(|file| name_key(&file.path)).collect();
            let (members, mut known): (Vec<_>, Vec<_>) = files
                .iter()
                .cloned()
                .partition(|file| file.member.group == group);
            known.extend(compared);
            *files = Arc::new(known);
            self.missed.extend(gone);
            let unread = members
                .into_iter()
                .filter(|file| !asked.contains(&name_key(&file.path)));
            self.missed.extend(unread);
        }
    }

    /// Takes the files known now, those of `missed` that are back among them.
    pub(super) fn know(&mut self, known: Arc<Vec<FoundFile>>) {
        let Stage::Found { files, .. } = &mut self.stage else {
            return;
        };
        if !Arc::ptr_eq(files, &known) {
            let paths: HashSet<&str> = known.iter().map(|file| file.path.as_str()).collect();
            self.missed
                .retain(|missed| !paths.contains(missed.path.as_str()));
            *files = known;
        }
    }
}

/// What tells two names apart: on Windows, a change of case keeps the file.
fn name_key(path: &str) -> String {
    match cfg!(windows) {
        true => path.to_lowercase(),
        false => path.to_owned(),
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
            let files = Arc::new(files);
            let comparison = {
                let Ok(_permit) = COMPARISONS.acquire().await else {
                    return;
                };
                let (files, token) = (files.clone(), token.clone());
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
                        results.compared(group, &files, compared, gone);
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
