use super::{chooser_places, without_labels, DropdownItem, FileChooserExtras, IconName};
use oxyde_lib::platform::FileChooserPlace;

fn labels(items: &[DropdownItem]) -> Vec<&str> {
    items
        .iter()
        .map(|item| match item.icon {
            Some(IconName::Separator) => "|",
            _ => item.label.as_str(),
        })
        .collect()
}

fn menu(labels: &[&str]) -> Vec<DropdownItem> {
    labels
        .iter()
        .map(|label| match *label {
            "|" => DropdownItem::separator(),
            label => DropdownItem::new(label, |_, _| {}),
        })
        .collect()
}

#[test]
fn denied_items_go_with_the_separators_they_leave_around() {
    let mut items = menu(&["New tab", "|", "Copy", "|", "Close tab"]);
    without_labels(&mut items, &["New tab", "Close tab"]);
    assert_eq!(labels(&items), ["Copy"]);

    let mut items = menu(&["Open", "New tab", "|", "Copy", "|", "Paste"]);
    without_labels(&mut items, &["New tab"]);
    assert_eq!(labels(&items), ["Open", "|", "Copy", "|", "Paste"]);

    let mut items = menu(&["Open", "|", "New tab", "|", "Copy"]);
    without_labels(&mut items, &["New tab"]);
    assert_eq!(labels(&items), ["Open", "|", "Copy"]);
}

#[test]
fn a_menu_without_denied_items_stays_as_it_is() {
    let mut items = menu(&["|", "Copy", "|"]);
    without_labels(&mut items, &["New tab"]);
    assert_eq!(labels(&items), ["|", "Copy", "|"]);
}

#[test]
fn an_application_s_places_are_named_by_their_folder_on_their_side() {
    let folder = std::env::temp_dir().join("Projects");
    let extras = FileChooserExtras {
        hide_pinned: true,
        places: vec![
            FileChooserPlace {
                path: folder.clone(),
                first: true,
            },
            FileChooserPlace {
                path: folder.join("Drafts"),
                first: false,
            },
        ],
        ..Default::default()
    };
    let places = chooser_places(&extras);
    assert!(places.hide_pinned);
    assert_eq!(places.first.len(), 1);
    assert_eq!(places.first[0].name, "Projects");
    assert_eq!(places.first[0].path, folder.to_string_lossy());
    assert_eq!(places.last[0].name, "Drafts");
}
