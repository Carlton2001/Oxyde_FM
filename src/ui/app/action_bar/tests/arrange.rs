use super::{arrange, BarEntry, Button, Opens, Source, SLOTS};
use crate::ui::components::dropdown::{DropdownItem, IconName};
use crate::ui::i18n::{I18n, Language, Message};

fn item(i18n: &I18n, message: Message) -> DropdownItem {
    DropdownItem::new(i18n.text(message).to_string(), |_, _| {})
}

fn buttons(entries: &[BarEntry]) -> Vec<&Button> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            BarEntry::Button(button) => Some(button),
            BarEntry::Separator => None,
        })
        .collect()
}

fn button<'a>(entries: &'a [BarEntry], i18n: &I18n, message: Message) -> &'a Button {
    buttons(entries)
        .into_iter()
        .find(|button| button.label.as_ref() == i18n.text(message).as_ref())
        .unwrap_or_else(|| panic!("no button for {message:?}"))
}

#[test]
fn fixed_places_stay_greyed_where_the_menus_do_not_offer_them() {
    let i18n = I18n::for_language(Language::French);
    let entries = arrange(&[], &[item(&i18n, Message::Paste)], &i18n, |_| true);
    assert_eq!(buttons(&entries).len(), SLOTS.len());
    assert!(button(&entries, &i18n, Message::Paste).item.is_some());
    assert!(button(&entries, &i18n, Message::Cut).item.is_none());
    assert!(button(&entries, &i18n, Message::Open).item.is_none());
}

#[test]
fn the_selection_menu_comes_first_and_entries_show_once() {
    let i18n = I18n::for_language(Language::English);
    let target = Source::Selection("C:\\a".into());
    let selection = [
        (item(&i18n, Message::Properties), target.clone()),
        (item(&i18n, Message::Cut), target.clone()),
    ];
    let folder = [
        item(&i18n, Message::Properties),
        item(&i18n, Message::MapNetworkDrive),
        item(&i18n, Message::MapNetworkDrive),
    ];
    let entries = arrange(&selection, &folder, &i18n, |_| true);
    assert_eq!(button(&entries, &i18n, Message::Properties).source, target);
    let network = buttons(&entries)
        .into_iter()
        .filter(|button| button.label.as_ref() == i18n.text(Message::MapNetworkDrive).as_ref())
        .count();
    assert_eq!(network, 1);
    assert_eq!(buttons(&entries).len(), SLOTS.len() + 1);
}

#[test]
fn sections_are_separated_and_history_matches_by_icon() {
    let i18n = I18n::for_language(Language::English);
    let undo = DropdownItem::new("Undo the copy", |_, _| {}).icon(IconName::Undo);
    let entries = arrange(&[], &[undo], &i18n, |_| true);
    assert!(!matches!(entries.first(), Some(BarEntry::Separator)));
    assert!(!matches!(entries.last(), Some(BarEntry::Separator)));
    assert!(entries
        .windows(2)
        .all(|pair| !matches!(pair, [BarEntry::Separator, BarEntry::Separator])));
    let undo = buttons(&entries)
        .into_iter()
        .find(|button| button.icon == "icons/undo-2.svg")
        .unwrap();
    assert_eq!(undo.label.as_ref(), "Undo the copy");
    assert!(undo.item.is_some());
}

#[test]
fn dimmed_entries_grey_and_whole_bin_actions_carry_their_label() {
    let i18n = I18n::for_language(Language::French);
    let mut restore_all = item(&i18n, Message::TrashRestoreAll).icon(IconName::Restore);
    restore_all.is_dimmed = true;
    let entries = arrange(
        &[],
        &[restore_all, item(&i18n, Message::TrashDeletePermanent)],
        &i18n,
        |_| true,
    );
    let restore_all = button(&entries, &i18n, Message::TrashRestoreAll);
    assert!(restore_all.labelled && restore_all.item.is_none());
    let delete = button(&entries, &i18n, Message::TrashDeletePermanent);
    assert!(delete.delete && delete.destructive && delete.item.is_some());
    assert_eq!(delete.icon, "icons/trash-2.svg");
}

#[test]
fn submenus_open_under_their_button() {
    let i18n = I18n::for_language(Language::English);
    let sort = item(&i18n, Message::SortBy)
        .stay_open(true)
        .has_submenu(true)
        .on_hover(|_, _, _| {});
    let entries = arrange(&[], &[sort], &i18n, |_| true);
    assert_eq!(
        button(&entries, &i18n, Message::SortBy).opens,
        Opens::Menu(super::Dropdown::Submenu)
    );
    assert_eq!(button(&entries, &i18n, Message::Copy).opens, Opens::Split);
}
