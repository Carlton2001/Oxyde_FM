use super::{entry_anchor, rail_anchor};
use gpui::{point, px};

#[test]
fn pinned_menu_aligns_with_outer_rail_edge_at_every_scale() {
    for rem in [12.0, 16.0, 24.0] {
        let origin = point(px(8.0), px(73.0));
        let position = rail_anchor(origin, px(rem), 1.0).top_right();
        assert_eq!(position.y, origin.y);
        assert_eq!(position.x, px(8.0 + 2.5 * rem));
        assert_eq!(position.x - (origin.x + px(2.0 * rem)), px(0.5 * rem));
    }
}

#[test]
fn pinned_menu_follows_a_larger_rail() {
    let origin = point(px(8.0), px(73.0));
    let anchor = rail_anchor(origin, px(16.0), 1.5);
    assert_eq!(anchor.top_right().x, px(8.0 + (2.25 * 1.5 + 0.25) * 16.0));
    assert_eq!(anchor.size.height, px(2.25 * 1.5 * 16.0));
}

#[test]
fn favorites_menu_opens_past_the_expanded_sidebar_edge() {
    for rem in [12.0, 16.0, 24.0] {
        // Scrolled sideways, the entry starts left of the list's margin.
        for x in [8.0, -40.0] {
            let origin = point(px(x), px(73.0));
            let position = entry_anchor(origin, px(240.0), px(rem)).top_right();
            assert_eq!(position, point(px(240.0 + 0.25 * rem), origin.y));
        }
    }
}
