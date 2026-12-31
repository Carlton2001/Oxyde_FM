use super::*;
use crate::date_groups::{DateGroup, GroupKey};

fn frame(width: f32) -> Frame {
    Frame {
        width,
        size: GridSize::Medium,
        scrollbar: 12.0,
        scale: 16.0,
        shapes: 0,
    }
}

fn files(range: std::ops::Range<usize>) -> Vec<DisplayRow> {
    range.map(|index| DisplayRow::Files(vec![index])).collect()
}

fn header(group: DateGroup, count: usize) -> DisplayRow {
    DisplayRow::Header(GroupKey::Date(group), count)
}

/// Three columns of 200 pixels, whose square pictures are 200 high, margins included.
fn gallery(rows: Vec<DisplayRow>, count: usize, ratios: &[f32]) -> Gallery {
    let gallery = Gallery::lay_out(Arc::new(rows), count, frame(620.0), |index| {
        Shape::Picture(ratios.get(index).copied().unwrap_or(1.0))
    });
    assert_eq!(gallery.column_width, 200.0);
    gallery
}

fn columns(gallery: &Gallery) -> Vec<usize> {
    gallery.places.iter().map(|place| place.column).collect()
}

#[test]
fn a_picture_goes_to_the_shortest_column() {
    // The first is twice as high: its column gets nothing on the second line.
    let gallery = gallery(files(0..6), 6, &[0.5]);
    assert_eq!(columns(&gallery), [0, 1, 2, 1, 2, 0]);
    assert_eq!(gallery.places[0].height, 2.0 * 196.0 + 4.0);
    assert_eq!(gallery.places[3].top, 200.0);
    assert_eq!(gallery.places[5].top, 396.0);
    assert_eq!(gallery.height, 596.0);
    let tops: Vec<f32> = gallery.places.iter().map(|place| place.top).collect();
    assert!(tops.is_sorted(), "{tops:?}");
}

#[test]
fn entries_without_a_picture_keep_the_card_of_the_grid() {
    let gallery = Gallery::lay_out(Arc::new(files(0..4)), 4, frame(620.0), |index| {
        if index < 2 {
            Shape::Card
        } else {
            Shape::Picture(1.0)
        }
    });
    let card = CardLayout::Grid(GridSize::Medium).row_height();
    assert_eq!(gallery.places[0].height, card);
    assert!(!gallery.places[0].picture && gallery.places[2].picture);
    // Under the first card, the shortest.
    assert_eq!((gallery.places[3].column, gallery.places[3].top), (0, card));
}

#[test]
fn a_group_starts_below_the_longest_column_of_the_one_before() {
    let mut rows = vec![header(DateGroup::Today, 2)];
    rows.extend(files(0..2));
    rows.push(header(DateGroup::Older, 2));
    rows.extend(files(3..5));
    // The third entry belongs to a folded group.
    let gallery = gallery(rows, 5, &[1.0, 0.5]);
    let heading = crate::style::row_height();
    assert_eq!(gallery.headers, [(0, 0.0), (3, heading + 396.0)]);
    assert_eq!(gallery.places[2].top, 2.0 * heading + 396.0);
    assert_eq!(columns(&gallery), [0, 1, 0, 1]);
    assert!(gallery.place(2).is_none());
    assert_eq!(gallery.place(3).unwrap().top, 2.0 * heading + 396.0);
}

#[test]
fn only_the_cards_in_view_are_found() {
    let gallery = gallery(files(0..30), 30, &[0.5]);
    let shown = |top, bottom| -> Vec<usize> {
        gallery
            .between(top, bottom)
            .map(|place| place.index)
            .collect()
    };
    assert_eq!(shown(0.0, 100.0), [0, 1, 2]);
    // The high one still shows below the line of the others.
    assert_eq!(shown(250.0, 300.0), [0, 3, 4]);
    assert_eq!(gallery.position_at(250.0), 0);
    assert_eq!(gallery.position_at(gallery.height + 10.0), 30);
    // A rectangle in the margin between two columns meets no card.
    assert!(gallery.meeting(198.5, 201.5, 0.0, 100.0).is_empty());
    assert_eq!(gallery.meeting(150.0, 250.0, 0.0, 100.0), [0, 1]);
    assert_eq!(gallery.meeting(-50.0, 5.0, 300.0, 900.0), [0, 5, 8, 11]);
}

#[test]
fn keys_stay_in_the_column_and_go_to_the_card_beside() {
    let gallery = gallery(files(0..6), 6, &[0.5]);
    let step = |current, key| gallery.step(current, key, 300.0);
    assert_eq!(step(None, "down"), Some(0));
    assert_eq!(step(Some(0), "down"), Some(5));
    assert_eq!(step(Some(5), "up"), Some(0));
    assert_eq!(step(Some(5), "down"), Some(5));
    assert_eq!(step(Some(1), "down"), Some(3));
    // The middle of the high card is a little closer to the first line than to the second.
    assert_eq!(step(Some(0), "right"), Some(1));
    assert_eq!(step(Some(4), "left"), Some(3));
    assert_eq!(step(Some(4), "right"), Some(4));
    assert_eq!(step(Some(3), "left"), Some(0));
    assert_eq!(step(Some(4), "home"), Some(0));
    assert_eq!(step(Some(1), "end"), Some(5));
    assert_eq!(
        super::Gallery::lay_out(Arc::new(Vec::new()), 0, frame(620.0), |_| Shape::Card)
            .step(None, "down", 300.0),
        None
    );
}

#[test]
fn keys_cross_groups_that_have_fewer_cards_than_columns() {
    let mut rows = vec![header(DateGroup::Today, 3)];
    rows.extend(files(0..3));
    rows.push(header(DateGroup::Yesterday, 1));
    rows.extend(files(3..4));
    rows.push(header(DateGroup::Older, 5));
    rows.extend(files(4..9));
    let gallery = gallery(rows, 9, &[]);
    let step = |current, key| gallery.step(Some(current), key, 300.0);
    assert_eq!(step(2, "down"), Some(3));
    assert_eq!(step(3, "down"), Some(4));
    assert_eq!(step(6, "up"), Some(3));
    assert_eq!(step(3, "up"), Some(0));
    assert_eq!(step(3, "right"), Some(3));
}

#[test]
fn a_page_goes_one_screen_further_in_the_column() {
    let gallery = gallery(files(0..60), 60, &[]);
    let step = |current, key| gallery.step(Some(current), key, 700.0);
    // 630 pixels further: three lines of 200.
    assert_eq!(step(1, "pagedown"), Some(10));
    assert_eq!(step(10, "pageup"), Some(1));
    assert_eq!(step(1, "pageup"), Some(1));
    assert_eq!(step(58, "pagedown"), Some(58));
    assert_eq!(step(52, "pagedown"), Some(58));
}

#[test]
fn a_narrow_pane_has_one_column() {
    let gallery = Gallery::lay_out(Arc::new(files(0..3)), 3, frame(60.0), |_| {
        Shape::Picture(1.0)
    });
    assert_eq!(columns(&gallery), [0, 0, 0]);
    assert_eq!(gallery.column_width, 192.0);
}
