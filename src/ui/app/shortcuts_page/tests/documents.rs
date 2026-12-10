use super::source;
use crate::ui::i18n::{I18n, Language};
use crate::ui::shortcuts::Command;

/// Each page names every command of the registry by its keys, as the interface writes
/// them in that language: a shortcut added or changed must be written there too.
#[test]
fn every_page_lists_every_command() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let page = source(language);
        for command in Command::ALL {
            let label = format!("`{}`", command.label(&i18n));
            assert!(
                page.contains(&label),
                "{} lacks {label} ({command:?})",
                language.as_str()
            );
        }
    }
}
