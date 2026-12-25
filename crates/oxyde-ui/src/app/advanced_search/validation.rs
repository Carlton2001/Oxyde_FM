use super::window::keeps_open;
use super::AdvancedSearchWindow;
use crate::format::size_in_bytes;
use gpui::*;
use oxyde_search::commands::search::AdvancedSearchOptions;

pub fn parse_advanced_path(path: &str) -> Option<(String, AdvancedSearchOptions)> {
    let (kind, root, options): (String, String, AdvancedSearchOptions) =
        serde_json::from_str(path.strip_prefix("search://")?).ok()?;
    (kind == "advanced").then_some((root, options))
}

/// The folder typed, without the separator a completed path ends with, unless it names
/// a drive or the root.
fn folder_text(text: &str) -> String {
    let text = text.trim();
    let trimmed = text.trim_end_matches(std::path::is_separator);
    if trimmed.len() < text.len() && std::path::Path::new(text).parent().is_some() {
        trimmed.to_string()
    } else {
        text.to_string()
    }
}

/// How long the folder typed may take to be found before the field refuses it, as the
/// path bar's.
const FOLDER_CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

impl AdvancedSearchWindow {
    /// Searches once the folder is found, as Enter in the folder field checks it first.
    pub(super) fn submit_advanced_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.check_search_folder(true, window, cx);
    }

    /// Checks off the UI thread that the folder typed exists, as the path bar does. Found,
    /// it is written back as searched and Enter goes back to the search, or the search
    /// starts; missing, the field shakes in red and keeps the focus.
    pub(super) fn check_search_folder(
        &mut self,
        search: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &mut self.advanced_search else {
            return;
        };
        let typed = d.values[1].clone();
        let folder = folder_text(&crate::components::input::navigation_path_text(&typed));
        let timer = cx.background_executor().timer(FOLDER_CHECK_TIMEOUT);
        d.folder_check = Some(cx.spawn_in(window, async move |this, cx| {
            let path = oxyde_core::utils::path_text::decode(&folder);
            let check = cx.background_spawn(async move { path.is_dir() });
            // A share that does not answer: the field says no rather than waiting.
            let found = !folder.is_empty()
                && match futures::future::select(check, timer).await {
                    futures::future::Either::Left((found, _)) => found,
                    futures::future::Either::Right(_) => false,
                };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(d) = &mut this.advanced_search else {
                    return;
                };
                d.folder_check = None;
                // Typed over during the check: the new text waits for its own Enter.
                if d.values[1] != typed {
                    return;
                }
                let input = d.inputs[1].clone();
                if found {
                    d.values[1] = folder.clone();
                    let focus = d.focus.clone();
                    input.update(cx, |input, cx| {
                        if input.content() != folder {
                            input.set_content(folder, cx);
                        }
                    });
                    if search {
                        this.launch_search(window, cx);
                    } else {
                        window.focus(&focus, cx);
                    }
                } else {
                    d.folder_shake = d.folder_shake.wrapping_add(1);
                    input.update(cx, |input, cx| input.mark_invalid(cx));
                    let focus = input.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                }
                cx.notify();
            });
        }));
    }

    /// Searches in the pane the window was opened from, whose window comes forward, and closes
    /// this one: the results' Modify opens it again on the same criteria.
    fn launch_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.advanced_search else {
            return;
        };
        let parse = || -> Result<AdvancedSearchOptions, ()> {
            let size = |index: usize| -> Result<Option<u64>, ()> {
                size_in_bytes(&d.values[index], d.unit)
            };
            let date = |index: usize| -> Result<Option<u64>, ()> {
                let v = d.values[index].trim();
                if v.is_empty() {
                    return Ok(None);
                }
                let day = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").map_err(|_| ())?;
                let time = day
                    .and_hms_opt(
                        if index == 6 { 23 } else { 0 },
                        if index == 6 { 59 } else { 0 },
                        if index == 6 { 59 } else { 0 },
                    )
                    .ok_or(())?;
                use chrono::TimeZone;
                // Midnight skipped by a clock change: the day starts an hour later.
                let timestamp = chrono::Local
                    .from_local_datetime(&time)
                    .earliest()
                    .or_else(|| {
                        chrono::Local
                            .from_local_datetime(&(time + chrono::Duration::hours(1)))
                            .earliest()
                    })
                    .ok_or(())?
                    .timestamp_millis();
                // Dates before 1970 bound nothing finer than the earliest representable time.
                Ok(Some(
                    u64::try_from(timestamp + if index == 6 { 999 } else { 0 }).unwrap_or(0),
                ))
            };
            let o = AdvancedSearchOptions {
                query: d.values[0].trim().into(),
                content: d.values[2].trim().into(),
                regex: d.flags[0],
                content_regex: d.flags[1],
                recursive: d.flags[2],
                archives: d.flags[3],
                case_sensitive: d.flags[4],
                ignore_accents: d.flags[5],
                min_size: size(3)?,
                max_size: size(4)?,
                min_date: date(5)?,
                max_date: date(6)?,
            };
            o.validate().map_err(|_| ())?;
            Ok(o)
        };
        let Ok(options) = parse() else {
            self.advanced_search.as_mut().unwrap().error = true;
            cx.notify();
            return;
        };
        // A folder chooser it asked for comes forward first.
        if keeps_open(&self.owner, window, cx) {
            return;
        }
        let pane = d.pane.clone();
        let root = folder_text(&d.values[1]);
        let path = format!(
            "search://{}",
            serde_json::to_string(&("advanced", root, options)).expect("search options")
        );
        self.advanced_search.as_mut().unwrap().error = false;
        cx.notify();
        let (owner, this) = (self.owner.clone(), window.window_handle());
        cx.defer(move |cx| {
            let _ = owner.update(cx, |owner, cx| {
                // The pane closed since the dialog opened: search in the active one.
                let pane = if owner.enter_window_of_pane(&pane) {
                    pane
                } else {
                    owner.state.active_pane_id.clone()
                };
                let tab = owner
                    .state
                    .find_pane_mut(&pane)
                    .map(|found| found.active_tab_mut());
                let again = tab.is_some_and(|tab| {
                    // Searched on purpose: what the same search found before is not taken up.
                    tab.results = None;
                    tab.path == path
                });
                if again {
                    owner.load_path(&pane, path, cx);
                } else {
                    owner.navigate_to(&pane, path, cx);
                }
                if let Some(window) = owner.current_main_window() {
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, _| window.activate_window());
                    });
                }
            });
            // After the main window came forward: closing the window in front first could
            // let another application's come instead.
            cx.defer(move |cx| {
                let _ = this.update(cx, |_, window, cx| {
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window()
                });
            });
        });
    }
}

#[cfg(test)]
#[path = "tests/validation.rs"]
mod tests;
