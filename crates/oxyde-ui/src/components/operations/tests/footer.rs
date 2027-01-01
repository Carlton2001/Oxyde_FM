use super::footer_shows;

#[::core::prelude::v1::test]
fn a_button_goes_with_what_it_acts_on() {
    let shown = |asking, running| {
        (0..6)
            .filter(|index| footer_shows(*index, asking, running))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(true, Some(true)), [0, 1, 2, 3, 4, 5]);
    assert_eq!(shown(false, Some(true)), [0, 2, 3, 4, 5]);
    // Ended, only its removal is left of its commands.
    assert_eq!(shown(false, Some(false)), [0, 2, 5]);
    assert_eq!(shown(false, None), [0, 5]);
}
