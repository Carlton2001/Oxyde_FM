//! What a search looked for, as its tab, the history and its navigation bar tell it.
use super::{parse_search_path, RESULT_LIMIT};
use crate::app::advanced_search::parse_advanced_path;
use crate::app::results::SearchSummary;
use crate::components::file_list::bounds;
use crate::format::{date_pattern, format_number, format_size, DateFormat};
use crate::i18n::{FluentArgs, I18n, Message};
use crate::workspace::TabState;
use gpui::SharedString;
use oxyde_core::utils::path_text::display;
use oxyde_search::commands::search::AdvancedSearchOptions;

/// The text a search shows: its name pattern, or for an advanced search on the content
/// alone, the content searched.
fn shown_query(path: &str, query: String) -> String {
    if query.is_empty() {
        if let Some((_, options)) = parse_advanced_path(path) {
            return options.content;
        }
    }
    query
}

/// « “invoice” in Documents », or « Search in Documents » without a text.
pub fn search_label(path: &str, i18n: &I18n) -> Option<String> {
    if crate::app::duplicate_tab::is_duplicates_path(path) {
        return Some(i18n.text(Message::DuplicateTabTitle).to_string());
    }
    titled(path, Message::QuickSearchTitle, i18n)
}

/// What the search at `path` looked for and where, a text it looked for told by `message`.
fn titled(path: &str, message: Message, i18n: &I18n) -> Option<String> {
    let (root, query) = parse_search_path(path)?;
    let query = shown_query(path, query);
    let mut args = FluentArgs::new();
    args.set(
        "folder",
        std::path::Path::new(&root)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or(root),
    );
    let message = if query.is_empty() {
        Message::SearchTitleAll
    } else {
        args.set("query", query);
        message
    };
    Some(i18n.text_with_args(message, &args).to_string())
}

/// The criteria beside the name and the folder, each a text of its own.
fn criteria(options: &AdvancedSearchOptions, i18n: &I18n, format: DateFormat) -> Vec<String> {
    let valued = |message: Message, value: String| {
        let mut args = FluentArgs::new();
        args.set("value", value);
        i18n.text_with_args(message, &args).to_string()
    };
    let mut criteria = Vec::new();
    if !options.content.is_empty() {
        let content = options.content.clone();
        criteria.push(valued(Message::SearchCriterionContent, content));
    }
    let size =
        |bytes: Option<u64>| bytes.map(|bytes| format_size(bytes, false, false, i18n.language()));
    let sizes = bounds(size(options.min_size), size(options.max_size));
    if !sizes.is_empty() {
        criteria.push(valued(Message::TooltipSize, sizes));
    }
    let day = |ms: Option<u64>| {
        let date = chrono::DateTime::from_timestamp_millis(i64::try_from(ms?).ok()?)?;
        let local = date.with_timezone(&chrono::Local);
        Some(local.format(date_pattern(format)).to_string())
    };
    let days = bounds(day(options.min_date), day(options.max_date));
    if !days.is_empty() {
        criteria.push(valued(Message::TooltipModified, days));
    }
    for (set, message) in [
        (!options.recursive, Message::SearchCriterionThisFolder),
        (options.archives, Message::SearchCriterionArchives),
        (options.regex || options.content_regex, Message::Regex),
        (options.case_sensitive, Message::AdvancedCaseSensitive),
        (options.ignore_accents, Message::AdvancedIgnoreAccents),
    ] {
        if set {
            criteria.push(i18n.text(message).to_string());
        }
    }
    criteria
}

impl TabState {
    /// Whether the tab lists what an advanced search found. Read at each frame: it only
    /// looks at how the location starts, where a quick search has its folder.
    pub(crate) fn is_advanced_search(&self) -> bool {
        self.path.starts_with("search://[\"advanced\",")
    }

    /// « Search for “invoice” in Documents », or without the first words where they would
    /// take the room of the rest.
    pub(in crate::app) fn search_summary(
        &self,
        worded: bool,
        i18n: &I18n,
        format: DateFormat,
    ) -> SearchSummary {
        let whole = titled(&self.path, Message::SearchTitle, i18n).unwrap_or_default();
        let title = if worded {
            whole.clone()
        } else {
            search_label(&self.path, i18n).unwrap_or_default()
        };
        let root = parse_search_path(&self.path).map(|(root, _)| root);
        let criteria = parse_advanced_path(&self.path)
            .map(|(_, options)| criteria(&options, i18n, format))
            .unwrap_or_default();
        let mut tooltip = vec![whole];
        tooltip.extend(root.as_deref().map(display));
        tooltip.extend(criteria.iter().cloned());
        SearchSummary {
            icon: "icons/search.svg",
            title: title.into(),
            details: criteria.join(" • "),
            tooltip: tooltip.join("\n"),
            warning: self.search_warning(i18n),
        }
    }

    /// What the results lack, on one line, then why.
    fn search_warning(&self, i18n: &I18n) -> Option<(SharedString, String)> {
        let search = self.quick_search.as_ref()?;
        let mut warnings: Vec<(String, String)> = Vec::new();
        if search.stopped {
            let stopped = i18n.text(Message::ResultsStopped);
            warnings.push((stopped.trim_end_matches('.').to_owned(), String::new()));
        }
        if search.limited {
            let mut args = FluentArgs::new();
            let number = format_number(RESULT_LIMIT as u64, i18n.language());
            args.set("number", number);
            let limited = i18n.text_with_args(Message::QuickSearchLimited, &args);
            warnings.push((limited.to_string(), String::new()));
        }
        let archives = &search.archive_warnings;
        if archives.count > 0 {
            warnings.push((archives.label(i18n).to_string(), archives.detail(i18n)));
        }
        let contents = &search.content_warnings;
        if contents.count > 0 {
            warnings.push((contents.label(i18n).to_string(), contents.detail(i18n)));
        }
        if warnings.is_empty() {
            return None;
        }
        let labels: Vec<&str> = warnings.iter().map(|(label, _)| label.as_str()).collect();
        let details: Vec<&str> = warnings
            .iter()
            .flat_map(|(label, detail)| [label.as_str(), detail.as_str()])
            .filter(|line| !line.is_empty())
            .collect();
        Some((labels.join(" • ").into(), details.join("\n")))
    }
}

#[cfg(test)]
#[path = "tests/summary.rs"]
mod tests;
