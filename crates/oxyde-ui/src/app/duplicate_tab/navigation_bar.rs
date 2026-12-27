//! What the navigation bar of a duplicates tab says of its search: where it ran, and how many
//! files were not compared there.
use super::{parse_duplicates_path, Stage};
use crate::app::results::{location_name, SearchSummary};
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, Message};
use crate::workspace::TabState;
use gpui::SharedString;

/// How many files a comparison left out, for the reason `message` gives.
pub(super) fn left_out(message: Message, files: usize, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("count", files);
    args.set("number", format_number(files as u64, i18n.language()));
    i18n.text_with_args(message, &args)
}

/// One sentence for each reason, on a line of its own in the tooltip.
fn warning(unreadable: usize, online_only: usize, i18n: &I18n) -> Option<(SharedString, String)> {
    let told: Vec<SharedString> = [
        (Message::DuplicateUnreadable, unreadable),
        (Message::DuplicateOnlineOnly, online_only),
    ]
    .into_iter()
    .filter(|(_, files)| *files > 0)
    .map(|(message, files)| left_out(message, files, i18n))
    .collect();
    (!told.is_empty()).then(|| (told.join(" ").into(), told.join("\n")))
}

/// « Duplicates in Photos, Music », or the names alone, then the tooltip: the whole title,
/// and the paths on lines of their own.
fn searched(roots: &[String], worded: bool, i18n: &I18n) -> (SharedString, String) {
    let shown = |paths: Vec<String>, between: &str| {
        paths
            .iter()
            .map(|path| oxyde_core::utils::path_text::display(path))
            .collect::<Vec<_>>()
            .join(between)
    };
    let names = shown(roots.iter().map(|root| location_name(root)).collect(), ", ");
    let mut args = FluentArgs::new();
    args.set("folders", names.clone());
    let whole = i18n.text_with_args(Message::DuplicateSearchedIn, &args);
    let tooltip = format!("{whole}\n{}", shown(roots.to_vec(), "\n"));
    (if worded { whole } else { names.into() }, tooltip)
}

impl TabState {
    pub(in crate::app) fn duplicates_summary(&self, worded: bool, i18n: &I18n) -> SearchSummary {
        let roots = parse_duplicates_path(&self.path)
            .map(|(roots, _)| roots)
            .unwrap_or_default();
        let (title, tooltip) = searched(&roots, worded, i18n);
        let warning = match self.shown_duplicates().map(|results| &results.stage) {
            Some(Stage::Found {
                unreadable,
                online_only,
                ..
            }) => warning(*unreadable, *online_only, i18n),
            _ => None,
        };
        SearchSummary {
            icon: "icons/files.svg",
            title,
            details: String::new(),
            tooltip,
            warning,
        }
    }

    pub(in crate::app) fn is_searching_duplicates(&self) -> bool {
        matches!(
            self.shown_duplicates().map(|results| &results.stage),
            Some(Stage::Searching(_))
        )
    }
}

#[cfg(test)]
#[path = "tests/navigation_bar.rs"]
mod tests;
