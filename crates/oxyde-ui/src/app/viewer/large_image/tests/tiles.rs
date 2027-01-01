use super::{Layer, Tiles};
use crate::app::viewer::large_image::{
    geometry::{Area, Grid},
    ImageContent,
};
use gpui::RenderImage;
use std::sync::Arc;

const GRID: Grid = Grid {
    width: 8000,
    height: 6000,
};

fn pixels(width: u32, height: u32) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::from_pixel(width, height, image::Rgba([1, 2, 3, 255])),
    )]))
}

fn area(left: f64, top: f64, right: f64, bottom: f64) -> Area {
    Area {
        left,
        top,
        right,
        bottom,
    }
}

/// Makes every wanted tile.
fn fill(tiles: &mut Tiles) -> usize {
    let mut made = 0;
    while let Some(key) = tiles.next() {
        assert!(tiles.add(key, pixels(1, 1)));
        made += 1;
    }
    made
}

fn shown(tiles: &Tiles, seen: Area) -> Vec<Vec<u32>> {
    tiles
        .cells(GRID, seen)
        .into_iter()
        .map(|(_, layer)| match layer {
            Layer::Overview => Vec::new(),
            Layer::Tiles(tiles) => tiles.into_iter().map(|(key, _)| key.level).collect(),
        })
        .collect()
}

#[test]
fn one_tile_is_uploaded_per_frame_then_nothing_is_asked() {
    let seen = area(0.0, 0.0, 8000.0, 6000.0);
    let mut tiles = Tiles::default();
    // The overview took the first frame.
    let frame = tiles.plan(GRID, Some(2), seen, true);
    assert!(!frame.again);
    assert_eq!(fill(&mut tiles), 4);
    for uploaded in 1..=4 {
        let frame = tiles.plan(GRID, Some(2), seen, false);
        let cells = shown(&tiles, seen);
        assert_eq!(cells.iter().filter(|c| !c.is_empty()).count(), uploaded);
        assert_eq!(frame.again, uploaded < 4);
        assert!(frame.retired.is_empty());
    }
    assert!(tiles.next().is_none());
    assert!(!tiles.plan(GRID, Some(2), seen, false).again);
}

#[test]
fn the_previous_level_stays_until_the_current_one_is_shown() {
    let seen = area(0.0, 0.0, 2000.0, 2000.0);
    let mut tiles = Tiles::default();
    tiles.plan(GRID, Some(2), seen, false);
    fill(&mut tiles);
    tiles.plan(GRID, Some(2), seen, false);
    // Zoomed in: nothing of the new level yet, the old tile still shows.
    let frame = tiles.plan(GRID, Some(1), seen, false);
    assert!(frame.retired.is_empty());
    assert_eq!(shown(&tiles, seen), [[2]]);
    fill(&mut tiles);
    let frame = tiles.plan(GRID, Some(1), seen, false);
    assert_eq!(frame.retired.len(), 1);
    assert_eq!(shown(&tiles, seen), [[1]]);
    // A level passed before anything of it showed does not replace the last one seen.
    tiles.plan(GRID, Some(0), seen, false);
    assert!(shown(&tiles, seen).iter().all(|cell| cell == &[1]));
}

#[test]
fn old_and_far_tiles_are_given_back() {
    let mut tiles = Tiles::default();
    let corner = area(0.0, 0.0, 500.0, 500.0);
    tiles.plan(GRID, Some(0), corner, false);
    fill(&mut tiles);
    assert!(tiles.plan(GRID, Some(0), corner, false).retired.is_empty());
    // One tile away: kept. Further: given back.
    let near = area(1100.0, 0.0, 1500.0, 500.0);
    assert!(tiles.plan(GRID, Some(0), near, false).retired.is_empty());
    let far = area(5000.0, 4000.0, 5500.0, 4500.0);
    assert_eq!(tiles.plan(GRID, Some(0), far, false).retired.len(), 1);
    let made = fill(&mut tiles);
    assert!(made > 0);
    // The overview is enough: everything goes.
    assert_eq!(tiles.plan(GRID, None, far, false).retired.len(), made);
    assert_eq!(tiles.images().count(), 0);
}

#[test]
fn a_tile_left_behind_is_refused() {
    let mut tiles = Tiles::default();
    tiles.plan(GRID, Some(0), area(0.0, 0.0, 500.0, 500.0), false);
    let left = tiles.next().unwrap();
    tiles.plan(GRID, Some(1), area(0.0, 0.0, 500.0, 500.0), false);
    assert!(!tiles.add(left, pixels(1, 1)));
    assert_eq!(tiles.next().unwrap().level, 1);
    assert_eq!(tiles.clear().len(), 0);
    assert!(tiles.next().is_none());
}

#[test]
fn only_large_still_pictures_are_tiled_and_every_image_is_listed() {
    assert!(ImageContent::overview(&pixels(1600, 1200)).is_none());
    let animation = RenderImage::new(vec![
        image::Frame::new(image::RgbaImage::new(2000, 1500)),
        image::Frame::new(image::RgbaImage::new(2000, 1500)),
    ]);
    assert!(ImageContent::overview(&animation).is_none());
    let full = pixels(2001, 1500);
    let overview = ImageContent::overview(&full);
    let content = ImageContent::new(full.clone(), None).with_overview(overview);
    let images = content.images();
    assert_eq!(images.len(), 2);
    // Copy image and the labels read the picture itself.
    assert!(Arc::ptr_eq(&content.full, &full));
    assert_eq!(images[1].size(0).width.0, 1001);
    assert_eq!(images[1].size(0).height.0, 750);
}
