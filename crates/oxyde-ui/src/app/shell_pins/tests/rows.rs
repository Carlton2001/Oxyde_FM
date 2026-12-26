use super::{find, rows, Row};
use oxyde_platform_api::models::WinMenuItem;

fn entry(verb: Option<&str>, label: &str) -> WinMenuItem {
    WinMenuItem {
        id: 1,
        label: label.into(),
        verb: verb.map(str::to_owned),
        ..Default::default()
    }
}

fn shown(rows: &[Row]) -> Vec<(&str, bool)> {
    rows.iter()
        .map(|row| (row.entry.label.as_str(), row.offered))
        .collect()
}

#[test]
fn rows_follow_the_order_of_the_pins_whatever_the_case_of_the_verb() {
    let entries = [
        entry(Some("Edit"), "Modifier"),
        entry(Some("{A}"), "NanaZip"),
        entry(None, "Defender"),
    ];
    let pinned = ["{a}".to_owned(), "gone".to_owned(), "edit".to_owned()];
    let rows = rows(&pinned, &entries, &[]);
    assert_eq!(shown(&rows), [("NanaZip", true), ("Modifier", true)]);
}

#[test]
fn a_verb_two_entries_share_names_neither() {
    let entries = [entry(Some("run"), "One"), entry(Some("RUN"), "Two")];
    assert!(find(&entries, "run").is_none());
    assert!(find(&[entry(None, "None")], "").is_none());
}

#[test]
fn a_remembered_row_not_offered_is_dimmed_in_place() {
    let pinned = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
    let before = rows(
        &pinned,
        &[entry(Some("a"), "A"), entry(Some("b"), "B")],
        &[],
    );
    let after = rows(
        &pinned,
        &[entry(Some("b"), "B of x.txt"), entry(Some("c"), "C")],
        &before,
    );
    assert_eq!(
        shown(&after),
        [("A", false), ("B of x.txt", true), ("C", true)]
    );
}
