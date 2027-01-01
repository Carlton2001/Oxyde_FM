use super::{level_for, overview_level, Area, Grid, Key, Screen, INNER};
use oxyde_preview::utils::image_tiles::{level_region, Region, Source};

/// Sizes that are multiples of neither the tile nor the reductions, and elongated ones.
const SIZES: [(u32, u32); 5] = [
    (8000, 6000),
    (3001, 2047),
    (4097, 511),
    (16384, 200),
    (2045, 16384),
];

fn whole(grid: Grid) -> Area {
    Area {
        left: 0.0,
        top: 0.0,
        right: f64::from(grid.width),
        bottom: f64::from(grid.height),
    }
}

#[test]
fn the_level_is_the_coarsest_one_wide_enough() {
    assert_eq!(overview_level(8000, 6000), 3);
    assert_eq!(level_for(8000, 6000, 1000.0), None);
    assert_eq!(level_for(8000, 6000, 1001.0), Some(2));
    assert_eq!(level_for(8000, 6000, 2000.0), Some(2));
    assert_eq!(level_for(8000, 6000, 2001.0), Some(1));
    assert_eq!(level_for(8000, 6000, 4001.0), Some(0));
    assert_eq!(level_for(8000, 6000, 256_000.0), Some(0));
    assert_eq!(level_for(1600, 1300, 900.0), Some(0));
}

#[test]
fn tiles_cover_the_picture_without_overlap() {
    for (width, height) in SIZES {
        let grid = Grid { width, height };
        for level in 0..=overview_level(width, height) {
            let tiles: Vec<Key> = grid.range(level, whole(grid)).keys().collect();
            let area: f64 = tiles
                .iter()
                .map(|key| {
                    let part = grid.covered(*key);
                    assert!(part.right > part.left && part.bottom > part.top);
                    let (columns, rows) = grid.texels(*key);
                    assert!((1..=INNER).contains(&columns) && (1..=INNER).contains(&rows));
                    (part.right - part.left) * (part.bottom - part.top)
                })
                .sum();
            assert_eq!(area, f64::from(width) * f64::from(height), "level {level}");
        }
    }
}

#[test]
fn neighbors_share_their_edges_at_every_zoom_and_scale() {
    for (width, height) in SIZES {
        let grid = Grid { width, height };
        for zoom in [0.1, 0.37, 1.0, 1.25, 1.5, 3.3, 32.0] {
            let shown = f64::from(width) * zoom;
            let screen = Screen {
                left: -1234.0,
                top: 77.0,
                right: -1234.0 + shown.round(),
                bottom: 77.0 + (f64::from(height) * zoom).round().max(1.0),
                grid,
            };
            let level = level_for(width, height, shown as f32).unwrap_or(0);
            for key in grid.range(level, whole(grid)).keys() {
                let cell = screen.place(grid.covered(key));
                let right = Key {
                    x: key.x + 1,
                    ..key
                };
                let below = Key {
                    y: key.y + 1,
                    ..key
                };
                if grid.texels(right).0 > 0 {
                    assert_eq!(cell.right, screen.place(grid.covered(right)).left);
                } else {
                    assert_eq!(cell.right, screen.right);
                }
                if grid.texels(below).1 > 0 {
                    assert_eq!(cell.bottom, screen.place(grid.covered(below)).top);
                } else {
                    assert_eq!(cell.bottom, screen.bottom);
                }
            }
        }
    }
}

#[test]
fn only_the_tiles_seen_are_asked() {
    let grid = Grid {
        width: 8000,
        height: 6000,
    };
    let seen = Area {
        left: 1000.0,
        top: 0.0,
        right: 1030.0,
        bottom: 1022.0,
    };
    let keys: Vec<_> = grid.range(0, seen).keys().map(|k| (k.x, k.y)).collect();
    assert_eq!(keys, [(0, 0), (1, 0)]);
}

fn gradient(width: u32, height: u32) -> Vec<u8> {
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                [
                    (x * 255 / width) as u8,
                    (y * 255 / height) as u8,
                    ((x + y) % 251) as u8,
                    255,
                ]
            })
        })
        .collect()
}

#[test]
fn tiles_hold_the_pixels_of_the_picture() {
    let (width, height) = (2500u32, 1100u32);
    let pixels = gradient(width, height);
    let source = Source {
        pixels: &pixels,
        width,
        height,
        opaque: true,
    };
    let grid = Grid { width, height };
    for level in 0..2 {
        let columns = width.div_ceil(1 << level);
        let rows = height.div_ceil(1 << level);
        let at_once = level_region(
            source,
            level,
            Region {
                left: 0,
                top: 0,
                width: columns,
                height: rows,
            },
        );
        for key in grid.range(level, whole(grid)).keys() {
            let region = grid.region(key);
            let tile = level_region(source, level, region);
            for y in 0..region.height {
                for x in 0..region.width {
                    let px = (region.left + i64::from(x)).clamp(0, i64::from(columns) - 1);
                    let py = (region.top + i64::from(y)).clamp(0, i64::from(rows) - 1);
                    let got = &tile[(y * region.width + x) as usize * 4..][..4];
                    let want = &at_once[(py * i64::from(columns) + px) as usize * 4..][..4];
                    for channel in 0..4 {
                        assert!(
                            got[channel].abs_diff(want[channel]) <= u8::from(level > 0),
                            "level {level} tile {},{} at {x},{y}",
                            key.x,
                            key.y
                        );
                    }
                }
            }
        }
        if level == 0 {
            assert!(at_once == pixels);
        }
    }
}
