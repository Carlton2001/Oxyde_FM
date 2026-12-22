use super::{context_shortcut, DropdownItem, IconName};
use crate::ui::components::history_actions::operation_label;
use crate::ui::i18n::{I18n, Message};
use crate::ui::shortcuts::Command;
use oxyde_config::models::preferences::Language;
use oxyde_fs::models::TransactionType;

#[test]
fn permanent_delete_keeps_del_without_shift() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        let label = i18n.text(Message::TrashDeletePermanent);
        let item = DropdownItem::new(label.to_string(), |_, _| {});
        assert_eq!(
            context_shortcut(&item, &i18n, false),
            Some(Command::Delete.label(&i18n))
        );
        assert_eq!(
            context_shortcut(&item, &i18n, true),
            Some(Command::DeletePermanently.label(&i18n))
        );
    }
}

#[test]
fn history_shortcuts_follow_the_operation() {
    for language in Language::ALL {
        let i18n = I18n::for_language(language);
        for (message, icon, command) in [
            (Message::UndoOperation, IconName::Undo, Command::Undo),
            (Message::RedoOperation, IconName::Redo, Command::Redo),
        ] {
            let label = operation_label(&i18n, message, TransactionType::Rename);
            let item = DropdownItem::new(label, |_, _| {}).icon(icon);
            assert_eq!(
                context_shortcut(&item, &i18n, false),
                Some(command.label(&i18n))
            );
        }

        let reopen = DropdownItem::new(i18n.text(Message::ReopenClosedTab).to_string(), |_, _| {})
            .icon(IconName::ReopenClosedTab);
        assert_eq!(context_shortcut(&reopen, &i18n, false), None);
    }
}

#[test]
fn selection_entries_show_their_keys() {
    let i18n = I18n::for_language(Language::French);
    let item = DropdownItem::new(i18n.text(Message::SelectAll).to_string(), |_, _| {});
    assert_eq!(
        context_shortcut(&item, &i18n, false).as_deref(),
        Some("Ctrl+A")
    );
}
