use super::DuplicateWindow;
use gpui::{point, px, Context};
use oxyde_search::commands::duplicates::{
    find_duplicates, DuplicateSearchOptions, DuplicateSearchState,
};
use std::sync::Arc;

impl DuplicateWindow {
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        if self.running || !self.locations.has_selection() || !self.options.iter().any(|v| *v) {
            return;
        }
        self.running = true;
        self.searched = true;
        self.error = None;
        // Earlier results would otherwise stay under the progress message.
        self.groups = Arc::new(vec![]);
        self.filtered.clear();
        self.result_rows = Arc::default();
        self.collapsed = Default::default();
        self.filter_task = None;
        self.filtering = false;
        self.results_scroll.set_offset(point(px(0.0), px(0.0)));
        self.cancellation = Arc::new(DuplicateSearchState::new());
        let progress_token = self.cancellation.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            let keep_running = this
                .update(cx, |this, cx| {
                    if !this.running || !Arc::ptr_eq(&this.cancellation, &progress_token) {
                        return false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep_running {
                break;
            }
        })
        .detach();
        let cancellation = self.cancellation.clone();
        let paths = self.locations.selected_paths();
        let options = DuplicateSearchOptions {
            by_name: self.options[0],
            by_size: self.options[1],
            by_content: self.options[2],
        };
        let runtime = tokio::runtime::Handle::current();
        let worker = cx
            .background_executor()
            .spawn(async move { runtime.block_on(find_duplicates(&cancellation, paths, options)) });
        cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |this, cx| {
                this.running = false;
                if !this
                    .cancellation
                    .0
                    .load(std::sync::atomic::Ordering::Relaxed)
                {
                    match result {
                        Ok(groups) => {
                            this.groups = Arc::new(groups);
                            this.filtered.clear();
                            this.result_rows = Arc::default();
                            this.collapsed = Default::default();
                            this.update_filter(cx);
                        }
                        Err(e) => this.error = Some(e.to_string()),
                    }
                } else if this.groups.is_empty() {
                    // Stopped before any result: not "no duplicates", only no search done.
                    this.searched = false;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn update_filter(&mut self, cx: &mut Context<Self>) {
        self.prepare_results(true, cx);
    }

    pub(super) fn prepare_results(&mut self, debounce: bool, cx: &mut Context<Self>) {
        let groups = self.groups.clone();
        let query = self.query.clone();
        let collapsed = self.collapsed.clone();
        self.result_revision = self.result_revision.wrapping_add(1);
        let revision = self.result_revision;
        self.filtering = true;
        self.filter_task = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
            }
            let snapshot = groups.clone();
            let needle = query.trim().to_lowercase();
            let (indices, rows) = cx
                .background_executor()
                .spawn(async move {
                    let indices: Vec<_> = snapshot
                        .iter()
                        .enumerate()
                        .filter(|(_, group)| {
                            needle.is_empty()
                                || group.files.iter().any(|file| {
                                    contains_folded(&file.path, &needle)
                                        // The name ends the path: already searched.
                                        || (!file.path.ends_with(file.name.as_str())
                                            && contains_folded(&file.name, &needle))
                                })
                        })
                        .map(|(index, _)| index)
                        .collect();
                    let rows = Arc::new(super::presentation::Results::prepare(
                        &snapshot, &indices, &collapsed,
                    ));
                    (indices, rows)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if Arc::ptr_eq(&this.groups, &groups)
                    && this.query == query
                    && this.result_revision == revision
                {
                    this.filtered = indices;
                    this.result_rows = rows;
                    this.filtering = false;
                    cx.notify();
                }
            });
        }));
    }
}

/// Whether `haystack`, lowercased, holds `needle`, already lowercased and not
/// empty. An ASCII path, the common case, is not copied at each keystroke.
fn contains_folded(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() && needle.is_ascii() {
        return haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()));
    }
    haystack.to_lowercase().contains(needle)
}

#[cfg(test)]
#[path = "tests/search.rs"]
mod tests;
