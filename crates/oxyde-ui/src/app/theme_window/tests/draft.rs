use super::copy_name;
use crate::theme::{CustomTheme, ThemeId};

#[test]
fn a_copy_takes_the_first_free_number() {
    let named = |name: &str| CustomTheme::new(name.into(), name.into(), ThemeId::Dark, [0; 6]);
    assert_eq!(copy_name("Mine", &[named("Mine")]), "Mine 2");
    let themes = [named("Mine"), named("Mine 2")];
    assert_eq!(copy_name("Mine", &themes), "Mine 3");
    assert_eq!(copy_name("Mine 2", &themes), "Mine 3");
}
