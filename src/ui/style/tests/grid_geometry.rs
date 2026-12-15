use super::{logical, CardLayout, GridGeometry, GridSize, CARD_MARGIN};
use crate::ui::scale::{rem_pixels, set_reference};

#[test]
fn card_spans_follow_the_painted_slots_without_drifting() {
    for reference in [16, 24] {
        set_reference(reference);
        let margin = rem_pixels(CARD_MARGIN).as_f32();
        for layout in [CardLayout::Grid(GridSize::Medium), CardLayout::Tiles] {
            let grid = GridGeometry::for_viewport(layout, logical(1400.0), logical(12.0));
            assert!(grid.columns > 2);
            for column in 0..grid.columns {
                let (left, right) = grid.card_span(column);
                // The body the grid paints: the slot less a margin on each side.
                assert!((left - (column as f32 * grid.slot_width() + margin)).abs() < 0.01);
                assert!((right - left - (grid.slot_width() - 2.0 * margin)).abs() < 0.01);
                if column + 1 < grid.columns {
                    // Neighbours stay apart: the gap between them hits neither.
                    let (next, _) = grid.card_span(column + 1);
                    assert!((next - right - 2.0 * margin).abs() < 0.01);
                }
            }
        }
    }
    set_reference(16);
}
