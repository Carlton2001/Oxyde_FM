use super::{level_at, stepped, wheel_steps};
use gpui::{point, px, ScrollDelta};

#[test]
fn steps_return_to_the_five_percent_grid_and_stay_in_range() {
    assert_eq!(stepped(50, true), 55);
    assert_eq!(stepped(50, false), 45);
    assert_eq!(stepped(47, true), 50);
    assert_eq!(stepped(47, false), 45);
    assert_eq!(stepped(100, true), 100);
    assert_eq!(stepped(0, false), 0);
    assert_eq!(stepped(250, false), 95);
}

#[test]
fn the_slider_snaps_to_the_nearest_mark() {
    assert_eq!(level_at(-1.0), 0);
    assert_eq!(level_at(0.024), 0);
    assert_eq!(level_at(0.026), 5);
    assert_eq!(level_at(0.5), 50);
    assert_eq!(level_at(2.0), 100);
}

#[test]
fn a_notch_is_one_step_and_touchpads_add_up() {
    let mut pending = 0.0;
    assert_eq!(
        wheel_steps(&mut pending, ScrollDelta::Lines(point(0.0, -3.0))),
        -1
    );
    assert_eq!(
        wheel_steps(&mut pending, ScrollDelta::Pixels(point(px(0.0), px(15.0)))),
        0
    );
    assert_eq!(
        wheel_steps(&mut pending, ScrollDelta::Pixels(point(px(0.0), px(30.0)))),
        2
    );
    assert_eq!(pending, 5.0);
}
