use super::OxydeApp;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::components::tooltip::NativeTooltipExt;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use crate::workspace::remember_place;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::FileStamp;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// Results of an ordinary search, about 240 MB of them. Only the user goes past it, from the
/// results it cut.
const RESULT_LIMIT: usize = 500_000;

#[derive(Default)]
pub struct SearchCancellation(pub Arc<AtomicBool>);

#[derive(Clone)]
pub struct SearchInputSlide {
    pub(super) expanded: bool,
    pub(super) from: f32,
    pub(super) started: std::time::Instant,
    pub(super) revision: u64,
}

impl Default for SearchInputSlide {
    fn default() -> Self {
        Self {
            expanded: false,
            from: 0.0,
            started: std::time::Instant::now(),
            revision: 0,
        }
    }
}

pub(super) fn slide_progress(from: f32, expanded: bool, elapsed: f32) -> f32 {
    let t = elapsed.clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    from + (if expanded { 1.0 } else { 0.0 } - from) * eased
}

impl SearchInputSlide {
    pub(super) fn set_expanded(&mut self, expanded: bool) {
        if self.expanded == expanded {
            return;
        }
        self.from = slide_progress(
            self.from,
            self.expanded,
            self.started.elapsed().as_secs_f32() / 0.25,
        );
        self.expanded = expanded;
        self.started = std::time::Instant::now();
        self.revision = self.revision.wrapping_add(1);
    }
}
impl SearchCancellation {
    /// That of a search already stopped.
    fn over() -> Arc<Self> {
        Arc::new(Self(Arc::new(AtomicBool::new(true))))
    }
}

impl Drop for SearchCancellation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_search_path, search_path, slide_progress, SearchCancellation, SearchInputSlide,
    };
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    #[test]
    fn input_slide_opens_closes_and_can_reverse_without_jumping() {
        assert_eq!(slide_progress(0.0, true, 0.0), 0.0);
        assert_eq!(slide_progress(0.0, true, 0.5), 0.5);
        assert_eq!(slide_progress(0.0, true, 1.0), 1.0);
        assert_eq!(slide_progress(1.0, false, 0.5), 0.5);
        assert_eq!(slide_progress(1.0, false, 1.0), 0.0);
        let mut slide = SearchInputSlide::default();
        slide.set_expanded(true);
        slide.started = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(125))
            .unwrap_or_else(std::time::Instant::now);
        slide.set_expanded(false);
        assert!((slide.from - 0.5).abs() < 0.02);
        assert_eq!(slide_progress(slide.from, false, 0.0), slide.from);
        assert_eq!(slide_progress(slide.from, false, 1.0), 0.0);
    }

    #[test]
    fn history_paths_preserve_unc_and_query_punctuation() {
        for (root, query) in [
            (r"C:\Users\Été ?", "us?*.json"),
            (r"\\server\share", "a\"b&c#d"),
        ] {
            assert_eq!(
                parse_search_path(&search_path(root, query)),
                Some((root.to_owned(), query.to_owned()))
            );
        }
        assert!(parse_search_path("C:\\").is_none());
        assert!(parse_search_path("search://broken").is_none());
    }

    #[test]
    fn advanced_history_keeps_filters_without_reinterpreting_quick_queries() {
        let options = oxyde_search::commands::search::AdvancedSearchOptions {
            query: r"^Été\d".into(),
            regex: true,
            recursive: true,
            min_size: Some(1536),
            content: "résumé".into(),
            ..Default::default()
        };
        let root = r"\\server\share";
        let path = format!(
            "search://{}",
            serde_json::to_string(&("advanced", root, options)).unwrap()
        );
        assert_eq!(
            parse_search_path(&path),
            Some((root.into(), r"^Été\d".into()))
        );
        let (_, restored) = crate::app::advanced_search::parse_advanced_path(&path).unwrap();
        assert_eq!(restored.min_size, Some(1536));
        assert!(restored.regex);
        assert!(restored.recursive);
        assert_eq!(restored.content, "résumé");
        assert!(
            crate::app::advanced_search::parse_advanced_path(&search_path(
                root,
                "advanced-options:{}"
            ))
            .is_none()
        );
    }

    #[test]
    fn closing_last_search_state_cancels_worker() {
        let token = Arc::new(AtomicBool::new(false));
        let owner = Arc::new(SearchCancellation(token.clone()));
        let moved_tab = owner.clone();
        drop(owner);
        assert!(!token.load(Ordering::Relaxed));
        drop(moved_tab);
        assert!(token.load(Ordering::Relaxed));
    }

    #[test]
    fn revealing_result_expands_its_date_group_and_consumes_pending_path() {
        let mut tab = crate::workspace::TabState::new("tab".into(), "folder".into());
        tab.group_mode = crate::date_groups::GroupMode::Date;
        let modified = chrono::Local::now().timestamp_millis() as u64;
        let group = crate::date_groups::DateGroup::for_timestamp(
            modified,
            chrono::Local::now().date_naive(),
        );
        tab.collapsed_groups
            .insert(crate::date_groups::GroupKey::Date(group));
        std::sync::Arc::make_mut(&mut tab.files).push(oxyde_platform_api::models::FileEntry {
            name: "result.json".into(),
            path: "folder/result.json".into(),
            modified,
            ..Default::default()
        });
        tab.pending_reveal = Some("folder/result.json".into());
        tab.update_cache();
        tab.reveal_pending_item(800.0);
        assert!(tab.pending_reveal.is_none());
        assert!(!tab
            .collapsed_groups
            .contains(&crate::date_groups::GroupKey::Date(group)));
    }
}

#[derive(Clone, Default)]
pub struct QuickSearchState {
    pub root: String,
    pub query: String,
    pub running: bool,
    /// The user stopped it before its end.
    pub stopped: bool,
    pub limited: bool,
    /// The archives some results are in, as the search read them.
    pub archives: HashMap<PathBuf, FileStamp>,
    pub archive_warnings: ArchiveSearchWarnings,
    pub content_warnings: ContentSearchWarnings,
    pub cancellation: Arc<SearchCancellation>,
}

mod content_warnings;
mod summary;
pub use content_warnings::ContentSearchWarnings;
pub use summary::search_label;

#[derive(Clone, Default)]
pub struct ArchiveSearchWarnings {
    count: u64,
    first: Option<(String, String)>,
}

#[cfg(test)]
#[path = "search/tests/archive_limitations.rs"]
mod archive_limitation_tests;

impl ArchiveSearchWarnings {
    fn record(&mut self, path: String, detail: String) {
        self.count = self.count.saturating_add(1);
        if self.first.is_none() {
            self.first = Some((path, detail));
        }
    }

    fn label(&self, i18n: &crate::i18n::I18n) -> SharedString {
        let mut args = FluentArgs::new();
        args.set("count", self.count as f64);
        args.set(
            "number",
            crate::format::format_number(self.count, i18n.language()),
        );
        i18n.text_with_args(Message::QuickSearchArchivesSkipped, &args)
    }

    fn detail(&self, i18n: &crate::i18n::I18n) -> String {
        let Some((path, detail)) = &self.first else {
            return String::new();
        };
        use oxyde_search::commands::search::ArchiveSearchLimitation;
        let reason = if let Some(limitation) = ArchiveSearchLimitation::from_message(detail) {
            i18n.text(match limitation {
                ArchiveSearchLimitation::ContentNotSearched => {
                    Message::QuickSearchArchiveContentNotSearched
                }
                ArchiveSearchLimitation::DatesUnavailable => {
                    Message::QuickSearchArchiveDatesUnavailable
                }
            })
            .to_string()
        } else if oxyde_core::models::error::ArchiveLimitFailure::from_message(detail).is_some()
            || oxyde_core::models::error::ArchiveSourceConflict::from_message(detail)
            || oxyde_core::models::error::ArchiveListingFailure::from_message(detail).is_some()
        {
            crate::format::error_detail(detail, i18n)
        } else {
            i18n.text(Message::QuickSearchArchiveUnreadable).to_string()
        };
        let mut args = FluentArgs::new();
        args.set("path", path.clone());
        args.set("reason", reason);
        i18n.text_with_args(Message::QuickSearchArchiveSkippedDetail, &args)
            .to_string()
    }
}

#[cfg(test)]
mod archive_warning_tests {
    use super::*;
    use oxyde_config::models::preferences::Language;
    use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};

    #[::core::prelude::v1::test]
    fn archive_warnings_keep_a_single_sample_and_translate_after_a_language_change() {
        let mut warnings = ArchiveSearchWarnings::default();
        let path = "C:\\Données\\日本語 { $count }.zip";
        warnings.record(path.into(), "technical error in English".into());
        for language in Language::ALL {
            let i18n = crate::i18n::I18n::for_language(language);
            let label = warnings.label(&i18n);
            let detail = warnings.detail(&i18n);
            assert!(label.contains('1'));
            assert!(detail.contains(path));
            assert!(detail.contains(i18n.text(Message::QuickSearchArchiveUnreadable).as_ref()));
            assert!(!detail.contains("technical error in English"));
        }
        warnings.record("second.zip".into(), "another detail".into());
        assert_eq!(warnings.count, 2);
        assert_eq!(warnings.first.as_ref().unwrap().0, path);
        assert!(!warnings
            .detail(&crate::i18n::I18n::default())
            .contains("second.zip"));
        let french = crate::i18n::I18n::default();
        assert!(warnings
            .label(&french)
            .replace(['\u{2068}', '\u{2069}'], "")
            .contains("2 archives ignorées"));
        warnings.count = u64::MAX;
        warnings.record("third.zip".into(), String::new());
        assert_eq!(warnings.count, u64::MAX);
    }

    #[::core::prelude::v1::test]
    fn archive_warnings_translate_limits_without_losing_the_archive_path() {
        let mut warnings = ArchiveSearchWarnings::default();
        let failure = ArchiveLimitFailure {
            kind: ArchiveLimitKind::Depth,
            limit: 64,
        };
        warnings.record("C:\\deep.zip".into(), format!("Archive Error: {failure}"));
        for language in Language::ALL {
            let i18n = crate::i18n::I18n::for_language(language);
            let detail = warnings.detail(&i18n);
            assert!(detail.contains("C:\\deep.zip"));
            assert!(detail.contains("64"));
            assert!(detail.contains(&crate::format::error_detail(&failure.to_string(), &i18n)));
            assert!(!detail.contains("Archive limit exceeded"));
        }
        for failure in [
            oxyde_core::models::error::ArchiveListingFailure::MetadataLimit,
            oxyde_core::models::error::ArchiveListingFailure::WorkerFailed,
        ] {
            let mut warnings = ArchiveSearchWarnings::default();
            warnings.record("C:\\index.zip".into(), failure.to_string());
            for language in Language::ALL {
                let i18n = crate::i18n::I18n::for_language(language);
                let detail = warnings.detail(&i18n);
                assert!(
                    detail.contains("C:\\index.zip")
                        && detail
                            .contains(&crate::format::error_detail(&failure.to_string(), &i18n))
                );
                assert!(!detail.contains("Archive listing failed"));
            }
        }
    }
}

pub fn search_path(root: &str, query: &str) -> String {
    format!(
        "search://{}",
        serde_json::to_string(&(root, query)).expect("search strings")
    )
}

pub fn parse_search_path(path: &str) -> Option<(String, String)> {
    serde_json::from_str(path.strip_prefix("search://")?)
        .ok()
        .or_else(|| {
            super::advanced_search::parse_advanced_path(path)
                .map(|(root, options)| (root, options.query))
        })
}

impl OxydeApp {
    /// The quick search at the end of the bar, after `controls`, those of the search shown.
    /// They are part of it: a press on one must not fold the field, which would slide the
    /// button from under the pointer and lose the click.
    pub(crate) fn render_quick_search_control(
        &self,
        pane_id: &str,
        controls: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.state.find_pane(pane_id).expect("pane").active_tab();
        let theme = *cx.theme();
        let handle = cx.entity();
        let id = tab.id.clone();
        let pane_id = pane_id.to_owned();
        let expanded = tab.search_slide.expanded && tab.search_input.is_some();
        let slide_from = tab.search_slide.from;
        let slide_revision = tab.search_slide.revision;
        let outside_handle = handle.clone();
        let outside_id = id.clone();
        div()
            .id(SharedString::from(format!("quick-search-control-{id}")))
            .h_full()
            .flex()
            .flex_none()
            .items_center()
            .children(controls)
            // Collapsed, the separator meets the magnifier; the field brings its own gap.
            .child(crate::elements::separator::vertical(theme.border).mr_0())
            .when_some(tab.search_input.clone(), |bar, input| {
                let field = div()
                    .flex_none()
                    .overflow_hidden()
                    .h(crate::components::input::BAR_FIELD_HEIGHT)
                    // The one field without a frame: its text follows the separator, as the bar's own.
                    .child(div().w(rems(10.0)).h_full().child(input));
                bar.child(field.with_animation(
                    SharedString::from(format!("search-slide-{id}-{slide_revision}")),
                    Animation::new(std::time::Duration::from_millis(250)),
                    move |field, delta| {
                        let fraction = slide_progress(slide_from, expanded, delta);
                        field
                            .ml(rems(0.5 * fraction))
                            .w(rems(10.0 * fraction))
                            .opacity(fraction)
                    },
                ))
            })
            .child(
                crate::elements::bar_button::fill(
                    crate::elements::bar_button::cell(
                        SharedString::from(format!("quick-search-{id}")),
                        crate::style::NAV_BAR_HEIGHT,
                    ),
                    true,
                    false,
                    theme,
                )
                .fixed_tooltip(crate::components::tooltip::Tooltip::with_shortcut(
                    cx.i18n().text(Message::QuickSearchTooltip),
                    Some(
                        crate::shortcuts::Command::QuickSearch
                            .label(cx.i18n())
                            .into(),
                    ),
                ))
                .child(crate::elements::bar_button::icon(
                    "icons/search.svg",
                    theme.text,
                ))
                .on_click(move |_, window, cx| {
                    handle.update(cx, |this, cx| {
                        if expanded {
                            this.collapse_quick_search(&id, cx);
                            window.focus(&this.focus_handle, cx);
                        } else {
                            this.open_quick_search(&pane_id, window, cx);
                        }
                    });
                }),
            )
            .when(expanded, |control| {
                control.on_mouse_down_out(move |_, window, cx| {
                    outside_handle.update(cx, |this, cx| {
                        // In the trash, only the field tells what the list is filtered by.
                        let told = this.tab_mut(&outside_id).is_some_and(|tab| {
                            tab.filters_in_place() && !tab.search_text.trim().is_empty()
                        });
                        if told || !this.context_menus.is_empty() {
                            return;
                        }
                        this.leave_quick_search(&outside_id, window, cx);
                    });
                })
            })
            .into_any_element()
    }

    pub(super) fn stop_quick_search(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(id) {
            tab.search_revision = tab.search_revision.wrapping_add(1);
            if let Some(search) = &mut tab.quick_search {
                search.cancellation.0.store(true, Ordering::Relaxed);
                // The search alone keeps its own, so that its end can be waited for.
                search.cancellation = SearchCancellation::over();
                search.running = false;
                search.stopped = true;
            }
            tab.load_status = crate::workspace::TabLoadStatus::Ready;
            if tab.keep_found() {
                self.read_results_again(id, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn search_tab_location(&mut self, tab_id: &str) -> Option<(String, usize)> {
        if !self.enter_window_of_tab(tab_id) {
            return None;
        }
        let mut found = None;
        self.state.layout.visit_panes(&mut |pane| {
            if let Some(index) = pane.tabs.iter().position(|tab| tab.id == tab_id) {
                found = Some((pane.id.clone(), index));
            }
        });
        found
    }
    /// Unfolds and focuses the field.
    pub(crate) fn open_quick_search(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A search reads files through their paths, which a phone's have not.
        if self.state.find_pane(pane_id).is_some_and(|pane| {
            crate::platform::platform().is_portable_path(&pane.active_tab().path)
        }) {
            return;
        }
        // Their criteria are changed in their windows: here, their results are filtered.
        if self.state.find_pane(pane_id).is_some_and(|pane| {
            let tab = pane.active_tab();
            tab.is_duplicates() || tab.is_advanced_search()
        }) {
            self.focus_results_field(pane_id, window, cx);
            return;
        }
        let Some(pane) = self.state.find_pane(pane_id) else {
            return;
        };
        let tab_id = pane.active_tab().id.clone();
        if let Some(input) = pane.active_tab().search_input.clone() {
            let focus = input.read(cx).focus_handle.clone();
            if let Some(tab) = self.tab_mut(&tab_id) {
                tab.search_slide.set_expanded(true);
            }
            self.activate_pane(pane_id, cx);
            window.focus(&focus, cx);
            cx.notify();
            return;
        }
        let initial = pane.active_tab().search_text.clone();
        let handle = cx.entity();
        let change = handle.clone();
        let enter = handle.clone();
        let escape = handle.clone();
        let change_id = tab_id.clone();
        let enter_id = tab_id.clone();
        let escape_id = tab_id.clone();
        let input = cx.new(|cx| {
            TextInput::new(
                cx,
                cx.i18n().text(Message::QuickSearch),
                initial,
                move |text, _, cx| {
                    change.update(cx, |this, cx| {
                        this.change_search_text(&change_id, text.to_string(), cx)
                    });
                },
                move |_, cx| {
                    enter.update(cx, |this, cx| this.submit_quick_search(&enter_id, true, cx));
                },
                move |window, cx| {
                    escape.update(cx, |this, cx| {
                        this.clear_quick_search(&escape_id, cx);
                        window.focus(&this.focus_handle, cx);
                    });
                },
                move |input, selected, position, window, cx| {
                    handle.update(cx, |this, cx| {
                        this.open_text_context_menu(input, selected, position, window, cx)
                    });
                },
                TextInputOptions {
                    appearance: InputAppearance::Bare,
                    ..Default::default()
                },
                window,
            )
        });
        let focus = input.read(cx).focus_handle.clone();
        if let Some(tab) = self.tab_mut(&tab_id) {
            tab.search_input = Some(input);
            tab.search_slide = Default::default();
            tab.search_slide.set_expanded(true);
        }
        self.activate_pane(pane_id, cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Typing in a field of the tab `tab_id` is a deliberate use of its pane.
    pub(super) fn activate_pane_of_tab(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some((pane_id, _)) = self.search_tab_location(tab_id) {
            self.activate_pane(&pane_id, cx);
        }
    }

    pub(super) fn change_search_text(
        &mut self,
        tab_id: &str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.activate_pane_of_tab(tab_id, cx);
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        tab.search_text = text;
        if tab.is_duplicates() {
            self.refresh_duplicate_groups(tab_id, cx);
            return;
        }
        let filters = tab.filters_in_place();
        if filters {
            tab.invalidate_preparation();
        }
        tab.search_revision = tab.search_revision.wrapping_add(1);
        let running = |search: &&QuickSearchState| search.running && !filters;
        if let Some(search) = tab.quick_search.as_ref().filter(running) {
            search.cancellation.0.store(true, Ordering::Relaxed);
        }
        let revision = tab.search_revision;
        let id = tab_id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .tab_mut(&id)
                    .is_some_and(|tab| tab.search_revision == revision)
                {
                    this.submit_quick_search(&id, false, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Folds the field, and gives the files the keyboard it held.
    pub(super) fn leave_quick_search(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = self
            .tab_mut(tab_id)
            .and_then(|tab| tab.search_input.as_ref())
            .is_some_and(|input| input.read(cx).focus_handle.is_focused(window));
        self.collapse_quick_search(tab_id, cx);
        if focused {
            window.focus(&self.focus_handle, cx);
        }
    }

    fn collapse_quick_search(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.search_slide.set_expanded(false);
        }
        cx.notify();
    }

    /// Searches the text typed. The search already shown only runs again once over, and
    /// `again` asked for.
    fn submit_quick_search(&mut self, tab_id: &str, again: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        // Keep the trash listed: only what is displayed filters.
        if tab.filters_in_place() {
            self.prepare_current_tab(tab_id.to_owned(), cx);
            cx.notify();
            return;
        }
        let query = tab.search_text.trim().to_owned();
        if query.is_empty() {
            self.clear_quick_search(tab_id, cx);
            return;
        }
        let root = parse_search_path(&tab.path)
            .map(|(root, _)| root)
            .unwrap_or_else(|| tab.path.clone());
        let path = search_path(&root, &query);
        if tab.path == path
            && tab.quick_search.as_ref().is_some_and(|search| {
                !search.cancellation.0.load(Ordering::Relaxed) && (search.running || !again)
            })
        {
            return;
        }
        if !tab.path.starts_with("search://") {
            remember_place(&mut tab.back_stack, tab.path.clone());
        }
        tab.forward_stack.clear();
        tab.leave_folder_sizes();
        tab.path = path.clone();
        // Searched on purpose: nothing of the same search done before is taken up.
        tab.results = None;
        tab.clear_column_filters();
        tab.list_scroll = UniformListScrollHandle::new();
        tab.list_scroll_h.set_offset(point(px(0.0), px(0.0)));
        let index = self.search_tab_location(tab_id);
        if let Some((pane, index)) = index {
            self.request_quick_search(&pane, index, path, cx);
        }
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
    }

    pub(crate) fn clear_quick_search(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        if tab.is_duplicates() {
            self.clear_duplicate_text(tab_id, cx);
            return;
        }
        let root = parse_search_path(&tab.path).map(|(root, _)| root);
        tab.search_revision = tab.search_revision.wrapping_add(1);
        tab.search_text.clear();
        tab.search_input = None;
        if tab.filters_in_place() {
            self.prepare_current_tab(tab_id.to_owned(), cx);
            cx.notify();
            return;
        }
        if let Some(search) = tab.quick_search.take() {
            search.cancellation.0.store(true, Ordering::Relaxed);
        }
        let location = self.search_tab_location(tab_id);
        if let (Some(root), Some((pane, index))) = (root, location) {
            if self
                .state
                .find_pane(&pane)
                .is_some_and(|pane| pane.active_tab_index == index)
            {
                self.navigate_to(&pane, root, cx);
            } else {
                // A delayed clear still belongs to the tab where the text was edited.
                if let Some(tab) = self.tab_mut(tab_id) {
                    remember_place(&mut tab.back_stack, tab.path.clone());
                    tab.forward_stack.clear();
                    tab.leave_folder_sizes();
                    tab.leave_results();
                    tab.path = root.clone();
                    tab.clear_files();
                    tab.selected_paths.clear();
                    tab.selection_anchor = None;
                    tab.load_status = crate::workspace::TabLoadStatus::Loading;
                }
                self.request_tab_files(&pane, index, root, true, cx);
                self.save_workspace(cx);
            }
        }
        cx.notify();
    }

    /// The folder `tab_id` was being listed for is left.
    pub(super) fn forget_listing(&mut self, tab_id: &str) {
        self.pending_file_requests.remove(tab_id);
        if let Some(listing) = self.listing_cancels.remove(tab_id) {
            listing.store(true, Ordering::Release);
        }
    }

    pub(super) fn request_quick_search(
        &mut self,
        pane_id: &str,
        index: usize,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some((root, query)) = parse_search_path(&path) else {
            return;
        };
        let asked = self.asked();
        let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .and_then(|pane| pane.tabs.get_mut(index))
        else {
            return;
        };
        if let Some(search) = tab.quick_search.take() {
            search.cancellation.0.store(true, Ordering::Relaxed);
        }
        let options =
            super::advanced_search::parse_advanced_path(&path).map(|(_, options)| options);
        let query = options.as_ref().map(|o| o.query.clone()).unwrap_or(query);
        let cancellation = Arc::new(AtomicBool::new(false));
        tab.quick_search = Some(QuickSearchState {
            root: root.clone(),
            query: query.clone(),
            running: true,
            cancellation: Arc::new(SearchCancellation(cancellation.clone())),
            ..Default::default()
        });
        tab.start_results(&root, asked);
        let limit = if tab.results().is_some_and(|results| results.unlimited) {
            usize::MAX
        } else {
            RESULT_LIMIT
        };
        tab.search_text = query.clone();
        tab.files = Default::default();
        tab.update_cache();
        tab.selected_paths.clear();
        tab.selection_anchor = None;
        tab.load_status = crate::workspace::TabLoadStatus::Loading;
        let id = tab.id.clone();
        self.forget_listing(&id);
        let receiver = if let Some(options) = options {
            oxyde_search::commands::search::advanced_search(
                root,
                options,
                limit,
                self.show_hidden,
                self.show_system,
                cancellation.clone(),
            )
        } else {
            oxyde_search::commands::search::quick_search(
                root,
                query,
                limit,
                self.show_hidden,
                self.show_system,
                cancellation.clone(),
            )
        };
        let Some(presentation_handle) = self.handle.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            use oxyde_search::commands::search::QuickSearchEvent;
            use std::time::{Duration, Instant};
            let mut events = Vec::new();
            let mut done = false;
            // Showing results prepares the whole list again: the first ones show at once, then
            // the longer that takes, the more are shown together.
            let mut due = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
                if cancellation.load(Ordering::Relaxed) {
                    break;
                }
                for _ in 0..256 {
                    match receiver.try_recv() {
                        Ok(event) => {
                            done |= event.is_terminal();
                            events.push(event);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            if !done {
                                done = true;
                                events.push(QuickSearchEvent::Failed(
                                    "Search worker disconnected".into(),
                                ));
                            }
                            break;
                        }
                    }
                }
                if events.is_empty() || !(done || Instant::now() >= due) {
                    continue;
                }
                let batches: Vec<_> = events
                    .iter_mut()
                    .filter_map(|event| match event {
                        QuickSearchEvent::Batch(files) => Some(std::mem::take(files)),
                        _ => None,
                    })
                    .collect();
                if !batches.is_empty() {
                    let started = Instant::now();
                    let additions = cx
                        .background_executor()
                        .spawn(async move { batches.into_iter().flatten().collect::<Vec<_>>() })
                        .await;
                    let owner = super::file_preparation::Owner::Search {
                        id: id.clone(),
                        path: path.clone(),
                        cancellation: cancellation.clone(),
                    };
                    if !super::file_preparation::prepare(
                        &presentation_handle,
                        cx,
                        &owner,
                        crate::workspace::FileUpdate::Append(additions.into()),
                    )
                    .await
                    {
                        break;
                    }
                    let pause = started.elapsed() * 2;
                    due = Instant::now()
                        + pause.clamp(Duration::from_millis(100), Duration::from_secs(1));
                }
                if this
                    .update(cx, |this, cx| {
                        let Some(tab) = this.tab_mut(&id) else {
                            return;
                        };
                        if tab.path != path
                            || tab.quick_search.as_ref().is_none_or(|search| {
                                !Arc::ptr_eq(&search.cancellation.0, &cancellation)
                            })
                        {
                            return;
                        }
                        let mut outdated = false;
                        for event in events.drain(..) {
                            match event {
                                QuickSearchEvent::Batch(_) => {}
                                QuickSearchEvent::ArchiveSearched { path, stamp } => {
                                    if let Some(search) = &mut tab.quick_search {
                                        search.archives.insert(path, stamp);
                                    }
                                }
                                QuickSearchEvent::ArchiveSkipped { path, detail } => {
                                    if let Some(search) = &mut tab.quick_search {
                                        search.archive_warnings.record(path, detail);
                                    }
                                }
                                QuickSearchEvent::ContentSkipped { path, detail: _ } => {
                                    if let Some(search) = &mut tab.quick_search {
                                        search.content_warnings.record(path);
                                    }
                                }
                                QuickSearchEvent::Finished { limited } => {
                                    if let Some(search) = &mut tab.quick_search {
                                        search.running = false;
                                        search.limited = limited;
                                    }
                                    tab.load_status = crate::workspace::TabLoadStatus::Ready;
                                    outdated = tab.keep_found();
                                }
                                QuickSearchEvent::Failed(error) => {
                                    log::warn!("Quick search failed: {error}");
                                    if let Some(search) = &mut tab.quick_search {
                                        search.running = false;
                                    }
                                    tab.load_status = crate::workspace::TabLoadStatus::Error(
                                        Message::QuickSearchFailed,
                                    );
                                }
                            }
                        }
                        if outdated {
                            this.read_results_again(&id, cx);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                if done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}
