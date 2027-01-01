//! Where the tiles of a large picture lie, in its pixels and on screen.
use oxyde_preview::utils::image_tiles::Region;

/// Pixels of a level inside a tile; a border of one pixel surrounds them.
pub(super) const INNER: u32 = 1022;
/// Largest side of the reduced picture shown before the tiles.
const OVERVIEW_SIDE: u32 = 1024;
/// Larger pictures are painted from tiles.
const TILED_ABOVE: u64 = 2_000_000;

pub(super) fn is_large(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) > TILED_ABOVE
}

fn level_length(length: u32, level: u32) -> u32 {
    length.div_ceil(1 << level)
}

/// The first level that fits in one reduced picture.
pub(super) fn overview_level(width: u32, height: u32) -> u32 {
    let side = width.max(height);
    (0..31)
        .find(|level| level_length(side, *level) <= OVERVIEW_SIDE)
        .unwrap_or(31)
}

/// The coarsest level at least as wide as `shown` device pixels, or `None` when the
/// overview is enough.
pub(super) fn level_for(width: u32, height: u32, shown: f32) -> Option<u32> {
    let overview = overview_level(width, height);
    if level_length(width, overview) as f32 >= shown {
        return None;
    }
    Some(
        (1..overview)
            .rev()
            .find(|level| level_length(width, *level) as f32 >= shown)
            .unwrap_or(0),
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct Key {
    pub(super) level: u32,
    pub(super) x: u32,
    pub(super) y: u32,
}

/// A rectangle of the source picture: what a tile or the visible area covers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Area {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
}

impl Area {
    pub(super) fn intersect(&self, other: &Area) -> Option<Area> {
        let area = Area {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (area.left < area.right && area.top < area.bottom).then_some(area)
    }
}

/// Tiles of one level, ends excluded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Range {
    pub(super) level: u32,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Range {
    pub(super) fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        (self.top..self.bottom).flat_map(move |y| {
            (self.left..self.right).map(move |x| Key {
                level: self.level,
                x,
                y,
            })
        })
    }

    pub(super) fn contains(&self, key: Key) -> bool {
        key.level == self.level
            && (self.left..self.right).contains(&key.x)
            && (self.top..self.bottom).contains(&key.y)
    }

    /// With one more tile on every side.
    pub(super) fn widened(&self) -> Range {
        Range {
            level: self.level,
            left: self.left.saturating_sub(1),
            top: self.top.saturating_sub(1),
            right: self.right + 1,
            bottom: self.bottom + 1,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub(super) width: u32,
    pub(super) height: u32,
}

impl Grid {
    /// The tiles of `level` that show some of `area`.
    pub(super) fn range(&self, level: u32, area: Area) -> Range {
        let step = f64::from(INNER) * f64::from(1u32 << level);
        let tiles = |length: u32| level_length(length, level).div_ceil(INNER);
        let first = |at: f64, length| ((at / step).floor().max(0.0) as u32).min(tiles(length) - 1);
        let end = |at: f64, length| ((at / step).ceil().max(1.0) as u32).min(tiles(length));
        Range {
            level,
            left: first(area.left, self.width),
            top: first(area.top, self.height),
            right: end(area.right, self.width),
            bottom: end(area.bottom, self.height),
        }
    }

    /// Level pixels inside the tile, without its border.
    pub(super) fn texels(&self, key: Key) -> (u32, u32) {
        let count = |length: u32, index: u32| {
            INNER.min(level_length(length, key.level).saturating_sub(index * INNER))
        };
        (count(self.width, key.x), count(self.height, key.y))
    }

    /// The tile's pixels with their border, in level pixels.
    pub(super) fn region(&self, key: Key) -> Region {
        let (width, height) = self.texels(key);
        Region {
            left: i64::from(key.x) * i64::from(INNER) - 1,
            top: i64::from(key.y) * i64::from(INNER) - 1,
            width: width + 2,
            height: height + 2,
        }
    }

    /// The source rectangle of the tile's pixels. The last level pixel of a picture
    /// may stand for more than what is left of it: see [`Grid::covered`].
    pub(super) fn texel_area(&self, key: Key) -> Area {
        let factor = f64::from(1u32 << key.level);
        let (width, height) = self.texels(key);
        let left = f64::from(key.x * INNER) * factor;
        let top = f64::from(key.y * INNER) * factor;
        Area {
            left,
            top,
            right: left + f64::from(width) * factor,
            bottom: top + f64::from(height) * factor,
        }
    }

    /// The part of the picture the tile stands for.
    pub(super) fn covered(&self, key: Key) -> Area {
        let area = self.texel_area(key);
        Area {
            right: area.right.min(f64::from(self.width)),
            bottom: area.bottom.min(f64::from(self.height)),
            ..area
        }
    }
}

/// The picture's place on screen, in whole device pixels. Every edge is computed from
/// its place in the source, so two neighbors share the very same one.
#[derive(Clone, Copy)]
pub(super) struct Screen {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
    pub(super) grid: Grid,
}

impl Screen {
    pub(super) fn x(&self, source: f64) -> f64 {
        (self.left + (self.right - self.left) * source / f64::from(self.grid.width)).round()
    }

    pub(super) fn y(&self, source: f64) -> f64 {
        (self.top + (self.bottom - self.top) * source / f64::from(self.grid.height)).round()
    }

    /// Device pixels `(left, top, right, bottom)` of a source rectangle.
    pub(super) fn place(&self, area: Area) -> Area {
        Area {
            left: self.x(area.left),
            top: self.y(area.top),
            right: self.x(area.right),
            bottom: self.y(area.bottom),
        }
    }

    /// The source rectangle seen through `view`, in device pixels.
    pub(super) fn seen(&self, view: Area) -> Option<Area> {
        let shown = view.intersect(&Area {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        })?;
        let across = f64::from(self.grid.width) / (self.right - self.left);
        let down = f64::from(self.grid.height) / (self.bottom - self.top);
        Some(Area {
            left: (shown.left - self.left) * across,
            top: (shown.top - self.top) * down,
            right: (shown.right - self.left) * across,
            bottom: (shown.bottom - self.top) * down,
        })
    }
}

#[cfg(test)]
#[path = "tests/geometry.rs"]
mod tests;
