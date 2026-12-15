use crate::ui::scale::{logical, rem_pixels};
use gpui::*;
use std::sync::{Arc, LazyLock};

mod cards;
pub use cards::*;

pub static TNUM: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".to_string(), 1)])));

/// Tabular figures, for numbers that line up in a column or change in place:
/// metadata columns, counters, progress, clocks. Names and prose keep Inter's
/// proportional figures, whose 1 has no foot.
pub trait TabularFigures: Styled + Sized {
    fn tabular_figures(self) -> Self {
        self.font_features(TNUM.clone())
    }
}

impl<E: Styled> TabularFigures for E {}

pub const DEFAULT_FONT_WEIGHT: FontWeight = FontWeight::NORMAL;

/// Opacity of hidden and system entries wherever they are listed: panes, trees,
/// sidebars, breadcrumb menus and the file chooser.
pub const HIDDEN_OPACITY: f32 = 0.6;

/// GPUI's shadow presets use pixels; retain their colors and proportions while
/// scaling their geometry alongside the rest of the interface.
pub fn rem_shadow(large: bool) -> Vec<BoxShadow> {
    let mut preset = if large {
        div().shadow_lg()
    } else {
        div().shadow_md()
    };
    let factor = logical(1.0);
    let mut shadows = preset.style().box_shadow.take().unwrap_or_default();
    for shadow in &mut shadows {
        shadow.offset.x *= factor;
        shadow.offset.y *= factor;
        shadow.blur_radius *= factor;
        shadow.spread_radius *= factor;
    }
    shadows
}

/// libadwaita's popover shadow (`popover > contents`), its 1 px ring left to the menu's own
/// border. CSS blurs are twice the Gaussian deviation GPUI takes as its radius; the shadow
/// ends within the 2 rem margin of popup surfaces.
pub fn menu_shadow() -> Vec<BoxShadow> {
    let factor = logical(1.0);
    let layer = |alpha: f32, drop: f32, blur: f32, spread: f32| BoxShadow {
        color: hsla(0.0, 0.0, 0.0, alpha),
        offset: point(px(0.0), px(drop * factor)),
        blur_radius: px(blur / 2.0 * factor),
        spread_radius: px(spread * factor),
        inset: false,
    };
    vec![layer(0.09, 1.0, 5.0, 1.0), layer(0.05, 2.0, 14.0, 3.0)]
}

// Pane chrome follows the heights of the Tauri interface.
pub const TAB_BAR_HEIGHT: Rems = rems(2.25);
pub const TAB_MAX_WIDTH: Rems = rems(12.0);
// Tabs shrink down to this width before the strip starts scrolling.
pub const TAB_MIN_WIDTH: Rems = rems(7.0);
pub const NAV_BAR_HEIGHT: Rems = rems(2.25);
pub const STATUS_BAR_HEIGHT: Rems = rems(2.25);
/// Corner of the breadcrumb's segments and chevrons, as the path field that replaces them.
pub const CRUMB_RADIUS: Rems = rems(0.25);
/// Height of the breadcrumb's segments and separators, as the path field (`BAR_FIELD_HEIGHT`).
pub const CRUMB_HEIGHT: Rems = ROW_HEIGHT;
pub const COLUMN_HEADER_HEIGHT: Rems = rems(1.75);
pub fn column_header_height() -> f32 {
    rem_pixels(COLUMN_HEADER_HEIGHT).as_f32()
}

pub const ROW_HEIGHT: Rems = rems(1.75);
pub fn row_height() -> f32 {
    rem_pixels(ROW_HEIGHT).as_f32()
}

pub const DETAILS_HORIZONTAL_PADDING: Rems = rems(1.75);
pub fn details_horizontal_padding() -> f32 {
    rem_pixels(DETAILS_HORIZONTAL_PADDING).as_f32()
}

/// Height of a menu entry, as the bars and the settings rows.
pub const MENU_ITEM_HEIGHT: Rems = rems(2.25);
pub fn menu_item_height() -> f32 {
    rem_pixels(MENU_ITEM_HEIGHT).as_f32()
}

/// Height of a menu separator, its 1/16 rem line centered in it.
pub const MENU_SEPARATOR_HEIGHT: Rems = rems(0.5);
pub fn menu_separator_height() -> f32 {
    rem_pixels(MENU_SEPARATOR_HEIGHT).as_f32()
}

pub fn menu_list_max_height(viewport: f32, header: bool, maximum: f32) -> f32 {
    let chrome = logical(if header { 42.0 } else { 6.0 }) + logical(4.0);
    maximum.min((viewport - chrome - logical(16.0)).max(menu_item_height()))
}

/// Gives file names priority over metadata while keeping every column usable.
pub struct GridGeometry {
    pub columns: usize,
    pub cell_width: f32,
}

impl GridGeometry {
    pub fn for_viewport(layout: CardLayout, viewport: f32, scrollbar_width: f32) -> Self {
        let min_width = layout.min_width();
        let content_width =
            (viewport - logical(20.0) - scrollbar_width).max(min_width + logical(4.0));
        // Counted in the width the cells share, so none falls below its minimum.
        let columns = (content_width / min_width).floor().max(1.0) as usize;
        Self {
            columns,
            cell_width: content_width / columns as f32,
        }
    }

    /// The width each card takes in its row, its margins included.
    pub fn slot_width(&self) -> f32 {
        self.cell_width - logical(4.0)
    }

    /// Where the card of `column` paints its body, from the left of its row: its slot
    /// less the card margin on each side.
    pub fn card_span(&self, column: usize) -> (f32, f32) {
        let margin = rem_pixels(CARD_MARGIN).as_f32();
        let left = column as f32 * self.slot_width() + margin;
        (left, left + self.slot_width() - 2.0 * margin)
    }
}

/// Column reservations are kept at the baseline scale in TabState so they do
/// not depend on whether a background file load finishes before or after zoom.
pub struct DetailsColumnWidths {
    pub name: f32,
    pub location: f32,
    pub file_type: f32,
    pub size: f32,
    pub date: f32,
}

impl DetailsColumnWidths {
    pub fn content_width(&self) -> f32 {
        self.total() + details_horizontal_padding()
    }

    pub fn for_viewport_with_search(
        viewport: f32,
        file_type: f32,
        size: f32,
        date: f32,
        search: bool,
    ) -> Self {
        if !search {
            return Self::for_viewport(viewport, file_type, size, date);
        }
        let location_min = logical(180.0);
        let name_min = logical(220.0);
        let mut columns = Self::for_viewport(viewport - location_min, file_type, size, date);
        // Name and location share the space remaining after the metadata columns.
        // Keep their minima in narrow panes; only that case needs horizontal scrolling.
        let extra = (columns.name - name_min).max(0.0);
        columns.location = location_min + extra * 0.45;
        columns.name -= extra * 0.45;
        columns
    }

    pub fn for_viewport(viewport: f32, file_type: f32, size: f32, date: f32) -> Self {
        let name_min = logical(220.0);
        let available = (viewport - details_horizontal_padding()).max(0.0);
        let name_target = name_min.max(available * 0.4);
        // Sizes and dates keep their measured width, even in narrow panes.
        let minimums = [
            logical(64.0),
            logical(size).max(logical(64.0)),
            logical(date).max(logical(64.0)),
        ];
        let preferred = [
            logical(file_type).max(minimums[0]),
            logical(size).max(minimums[1]),
            logical(date).max(minimums[2]),
        ];
        let preferred_total: f32 = preferred.iter().sum();
        let shrinkable: f32 = preferred
            .iter()
            .zip(minimums)
            .map(|(width, min)| width - min)
            .sum();
        let deficit = (preferred_total - (available - name_target)).max(0.0);
        let shrink_ratio = if shrinkable > 0.0 {
            (deficit / shrinkable).min(1.0)
        } else {
            0.0
        };
        let widths = std::array::from_fn::<_, 3, _>(|index| {
            preferred[index] - (preferred[index] - minimums[index]) * shrink_ratio
        });
        Self {
            name: (available - widths.iter().sum::<f32>()).max(name_min),
            location: 0.0,
            file_type: widths[0],
            size: widths[1],
            date: widths[2],
        }
    }

    pub fn total(&self) -> f32 {
        self.name + self.location + self.file_type + self.size + self.date
    }
}

/// Baseline width: row padding, or header padding plus its sort/filter indicators.
pub(crate) fn metadata_column_width(content: f32, header: f32, filtered: bool) -> f32 {
    (content + 16.0)
        .max(header + 36.0 + if filtered { 16.0 } else { 0.0 })
        .ceil()
}

pub fn h_flex() -> Div {
    div().flex().flex_row().items_center()
}

#[cfg(test)]
mod tests {
    use super::{logical, row_height, CardLayout, DetailsColumnWidths, GridGeometry, GridSize};
    use crate::ui::scale::set_reference;

    #[test]
    fn search_columns_resize_together_and_scroll_only_below_their_minima() {
        set_reference(16);
        for reference in [16, 24, 32] {
            set_reference(reference);
            let mut previous = None;
            for width in [400.0, 800.0, 1000.0, 1400.0] {
                let viewport = logical(width);
                let columns = DetailsColumnWidths::for_viewport_with_search(
                    viewport, 100.0, 100.0, 180.0, true,
                );
                assert!(columns.name >= logical(220.0));
                assert!(columns.location >= logical(180.0));
                assert!(columns.file_type >= logical(64.0));
                assert_eq!(columns.size, logical(100.0));
                assert_eq!(columns.date, logical(180.0));
                if width >= 800.0 {
                    assert!((columns.content_width() - viewport).abs() < 0.01);
                } else {
                    let max_offset = columns.content_width() - viewport;
                    assert!(max_offset > logical(120.0));
                    assert_eq!(logical(120.0).min(max_offset), logical(120.0));
                }
                if let Some((name, location)) = previous {
                    assert!(columns.name >= name && columns.location >= location);
                }
                previous = Some((columns.name, columns.location));
            }
        }
        set_reference(16);
    }

    #[test]
    fn measured_metadata_widths_reserve_padding_and_header_indicators_only() {
        use super::metadata_column_width;
        assert_eq!(metadata_column_width(48.0, 28.0, false), 64.0);
        assert_eq!(metadata_column_width(48.0, 28.0, true), 80.0);
        assert_eq!(metadata_column_width(136.0, 75.0, false), 152.0);
        assert_eq!(metadata_column_width(190.0, 28.0, false), 206.0);
    }

    #[test]
    fn grid_and_detail_geometry_follow_the_reference_without_double_scaling() {
        set_reference(16);
        let medium = CardLayout::Grid(GridSize::Medium);
        let base_grid = GridGeometry::for_viewport(medium, 1000.0, logical(12.0));
        let base_columns = DetailsColumnWidths::for_viewport(600.0, 140.0, 100.0, 180.0);
        for reference in [10, 20, 24, 32] {
            set_reference(reference);
            let factor = reference as f32 / 16.0;
            let grid = GridGeometry::for_viewport(medium, 1000.0 * factor, logical(12.0));
            assert_eq!(grid.columns, base_grid.columns);
            assert!((grid.cell_width - base_grid.cell_width * factor).abs() < 0.01);
            let columns = DetailsColumnWidths::for_viewport(600.0 * factor, 140.0, 100.0, 180.0);
            assert!((columns.total() - base_columns.total() * factor).abs() < 0.01);
            assert!((columns.name - base_columns.name * factor).abs() < 0.01);
            assert_eq!(row_height(), 28.0 * factor);
            assert_eq!(medium.row_height(), 126.0 * factor);
        }
        set_reference(16);
    }
}

#[cfg(test)]
#[path = "style/tests/shadows.rs"]
mod shadow_tests;

#[cfg(test)]
#[path = "style/tests/size_column.rs"]
mod size_column_tests;

#[cfg(test)]
#[path = "style/tests/grid_geometry.rs"]
mod grid_geometry_tests;
