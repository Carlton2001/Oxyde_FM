use super::{arrange, ActionBarSize, BarEntry, Button, Dropdown, Opens, Source, SLOTS};
use crate::ui::components::dropdown::{DropdownItem, IconName};
use crate::ui::i18n::{I18n, Language, Message};

fn item(i18n: &I18n, message: Message) -> DropdownItem {
    DropdownItem::new(i18n.text(message).to_string(), |_, _| {})
}

fn buttons(entries: &[BarEntry]) -> Vec<&Button> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            BarEntry::Button(button) => Some(button.as_ref()),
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
fn places_stay_greyed_where_the_menus_do_not_offer_them() {
    let i18n = I18n::for_language(Language::French);
    let entries = arrange(&[], &[item(&i18n, Message::Paste)], &i18n, |_| true);
    assert_eq!(buttons(&entries).len(), SLOTS.len());
    assert!(button(&entries, &i18n, Message::Paste).acts());
    assert!(!button(&entries, &i18n, Message::Cut).acts());
    assert!(!button(&entries, &i18n, Message::Rename).acts());
}

#[test]
fn other_menu_entries_get_no_place() {
    let i18n = I18n::for_language(Language::English);
    let folder = [
        item(&i18n, Message::Open),
        item(&i18n, Message::OpenNewTab),
        item(&i18n, Message::MapNetworkDrive),
        item(&i18n, Message::TrashRestoreAll),
    ];
    let entries = arrange(&[], &folder, &i18n, |_| true);
    assert_eq!(buttons(&entries).len(), SLOTS.len());
    assert!(buttons(&entries).iter().all(|button| !button.acts()));
}

#[test]
fn the_selection_menu_comes_first() {
    let i18n = I18n::for_language(Language::English);
    let target = Source::Selection("C:\\a".into());
    let selection = [(item(&i18n, Message::Properties), target.clone())];
    let folder = [item(&i18n, Message::Properties)];
    let entries = arrange(&selection, &folder, &i18n, |_| true);
    assert_eq!(button(&entries, &i18n, Message::Properties).source, target);
}

#[test]
fn groups_are_separated_and_history_matches_by_icon() {
    let i18n = I18n::for_language(Language::English);
    let undo = DropdownItem::new("Undo the copy", |_, _| {}).icon(IconName::Undo);
    let entries = arrange(&[], &[undo], &i18n, |_| true);
    assert!(!matches!(entries.first(), Some(BarEntry::Separator)));
    assert!(!matches!(entries.last(), Some(BarEntry::Separator)));
    assert!(entries
        .windows(2)
        .all(|pair| !matches!(pair, [BarEntry::Separator, BarEntry::Separator])));
    let groups = SLOTS
        .windows(2)
        .filter(|pair| pair[0].group != pair[1].group);
    assert_eq!(
        entries
            .iter()
            .filter(|entry| matches!(entry, BarEntry::Separator))
            .count(),
        groups.count()
    );
    let undo = buttons(&entries)
        .into_iter()
        .find(|button| button.icon == "icons/undo-2.svg")
        .unwrap();
    assert_eq!(undo.label.as_ref(), "Undo the copy");
    assert!(undo.acts());
}

#[test]
fn delete_follows_the_permanent_entry() {
    let i18n = I18n::for_language(Language::French);
    let entries = arrange(
        &[],
        &[item(&i18n, Message::TrashDeletePermanent)],
        &i18n,
        |_| true,
    );
    let delete = button(&entries, &i18n, Message::TrashDeletePermanent);
    assert!(delete.delete && delete.destructive && delete.acts());
    assert_eq!(delete.icon, "icons/trash-off.svg");
}

#[test]
fn new_carries_its_label_and_opens_the_creation_entries() {
    let i18n = I18n::for_language(Language::English);
    let entries = arrange(&[], &[item(&i18n, Message::NewFolder)], &i18n, |_| true);
    let new = button(&entries, &i18n, Message::NewItem);
    assert!(new.labelled && new.item.is_none() && new.acts());
    assert_eq!(new.opens, Opens::Menu(Dropdown::New));
    assert_eq!(new.related.len(), 1);
}

#[test]
fn paste_offers_paste_into_folder_beside_it() {
    let i18n = I18n::for_language(Language::English);
    let mut into = item(&i18n, Message::PasteIntoFolder);
    let entries = arrange(&[], &[into.clone()], &i18n, |_| true);
    let paste = button(&entries, &i18n, Message::Paste);
    assert_eq!(paste.opens, Opens::Split(Dropdown::Related));
    assert!(!paste.acts() && paste.chevron_acts());
    into.is_dimmed = true;
    let entries = arrange(&[], &[into], &i18n, |_| true);
    assert!(!button(&entries, &i18n, Message::Paste).chevron_acts());
}

#[test]
fn submenus_open_under_their_button() {
    let i18n = I18n::for_language(Language::English);
    let sort = item(&i18n, Message::SortBy)
        .stay_open(true)
        .has_submenu(true)
        .on_hover(|_, _, _| {});
    let entries = arrange(&[], &[sort, item(&i18n, Message::Copy)], &i18n, |_| true);
    assert_eq!(
        button(&entries, &i18n, Message::SortBy).opens,
        Opens::Menu(Dropdown::Submenu)
    );
    let copy = button(&entries, &i18n, Message::Copy);
    assert_eq!(copy.opens, Opens::Split(Dropdown::Submenu));
    assert!(copy.chevron_acts());
}

#[test]
fn sizes_round_trip_and_unknown_values_fall_back_to_small() {
    for size in ActionBarSize::ALL {
        assert_eq!(ActionBarSize::from_config(size.to_config()), size);
    }
    assert_eq!(ActionBarSize::from_config(9), ActionBarSize::Small);
    assert_eq!(ActionBarSize::default().scale(), 1.0);
}
