//! What the navigation bar of a duplicates tab says of its search: where it ran, and how many
//! files could not be read there.
use super::{parse_duplicates_path, Stage};
use crate::app::results::{location_name, SearchSummary};
use crate::format::format_number;
use crate::i18n::{FluentArgs, I18n, Message};
use crate::workspace::TabState;
use gpui::SharedString;

fn unreadable_text(unreadable: usize, i18n: &I18n) -> SharedString {
    let mut args = FluentArgs::new();
    args.set("count", unreadable);
    args.set("number", format_number(unreadable as u64, i18n.language()));
    i18n.text_with_args(Message::DuplicateUnreadable, &args)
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
            Some(Stage::Found { unreadable, .. }) if *unreadable > 0 => {
                let text = unreadable_text(*unreadable, i18n);
                Some((text.clone(), text.to_string()))
            }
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
