use super::{columns, of_mode, step};
use crate::theme::{CustomTheme, ThemeChoice, ThemeId};

#[test]
fn arrows_follow_the_grid_and_stop_at_its_edges() {
    // Seven cards in rows of four.
    let go = |key, from| step(key, Some(from), 7, 4).unwrap();
    assert_eq!(go("right", 3), 4);
    assert_eq!(go("right", 6), 6);
    assert_eq!(go("left", 0), 0);
    assert_eq!(go("down", 1), 5);
    assert_eq!(go("down", 3), 6, "a shorter last row");
    assert_eq!(go("down", 5), 5);
    assert_eq!(go("up", 5), 1);
    assert_eq!(go("up", 2), 2);
    assert_eq!(go("end", 1), 6);
    assert_eq!(go("home", 6), 0);
    assert_eq!(step("down", None, 7, 4), Some(0));
    assert_eq!(step("down", None, 0, 4), None);
}

#[test]
fn every_theme_shows_once_and_a_users_goes_by_its_own_colors() {
    let pale = [0xf0f0f0, 0xffffff, 0xeeeeee, 0xffffff, 0x202020, 0x3050f0];
    let custom = [CustomTheme::new(
        "theme-1".into(),
        "Mine".into(),
        ThemeId::Dark,
        pale,
    )];
    let (light, dark) = (of_mode(true, &custom), of_mode(false, &custom));
    assert_eq!(light.len() + dark.len(), ThemeId::ALL.len() + 1);
    assert_eq!(light.last(), Some(&ThemeChoice::Custom("theme-1".into())));
}

#[test]
fn columns_follow_the_width() {
    assert_eq!(columns(53.0), 4);
    assert_eq!(columns(26.0), 2);
    assert_eq!(columns(5.0), 1);
}

#[test]
fn both_modes_offer_as_many_built_in_themes() {
    assert_eq!(of_mode(true, &[]).len(), of_mode(false, &[]).len());
}
