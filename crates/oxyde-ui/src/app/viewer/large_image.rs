//! The picture shown by the Viewer. Uploading a large one in a single frame freezes
//! the interface: it is painted from a reduced overview, then from tiles made in the
//! background and uploaded one per frame.
use super::{
    content::{retire_images, Content},
    Viewer,
};
use geometry::{Area, Grid, Key, Screen};
use gpui::*;
use image::RgbaImage;
use oxyde_preview::utils::image_tiles::{is_opaque, level_region, Region, Source};
use std::sync::Arc;
use tiles::{Layer, Tiles};

mod geometry;
mod tiles;

/// Takes back the pixel GPUI adds to a content mask when rounding it outwards.
const MASK_INSET: f64 = 0.02;

pub(super) struct ImageContent {
    /// The whole decoded picture, which Copy image and the labels read.
    pub(super) full: Arc<RenderImage>,
    /// The source's size in pixels, when it differs from the raster.
    pub(super) natural: Option<(u32, u32)>,
    large: Option<Box<Large>>,
}

/// What a large picture needs besides its pixels, made with their decoding.
pub(super) struct Overview {
    image: Arc<RenderImage>,
    opaque: bool,
}

struct Large {
    overview: Overview,
    tiles: Tiles,
    /// The window whose textures hold what was uploaded.
    window: Option<AnyWindowHandle>,
    overview_uploaded: bool,
    /// One tile is made at a time: the next is chosen when it is done.
    job: Option<Task<()>>,
}

fn render_image(width: u32, height: u32, pixels: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

fn source(image: &RenderImage, opaque: bool) -> Option<Source<'_>> {
    let size = image.size(0);
    Some(Source {
        pixels: image.as_bytes(0)?,
        width: size.width.0.max(0) as u32,
        height: size.height.0.max(0) as u32,
        opaque,
    })
}

impl ImageContent {
    pub(super) fn new(full: Arc<RenderImage>, natural: Option<(u32, u32)>) -> Self {
        Self {
            full,
            natural,
            large: None,
        }
    }

    /// The reduced picture of a large still one. Long: for a background job.
    pub(super) fn overview(full: &RenderImage) -> Option<Overview> {
        let size = full.size(0);
        let (width, height) = (size.width.0.max(0) as u32, size.height.0.max(0) as u32);
        if full.frame_count() != 1 || !geometry::is_large(width, height) {
            return None;
        }
        let opaque = is_opaque(full.as_bytes(0)?);
        let level = geometry::overview_level(width, height);
        let region = Region {
            left: 0,
            top: 0,
            width: width.div_ceil(1 << level),
            height: height.div_ceil(1 << level),
        };
        let pixels = level_region(source(full, opaque)?, level, region);
        Some(Overview {
            image: render_image(region.width, region.height, pixels)?,
            opaque,
        })
    }

    pub(super) fn with_overview(mut self, overview: Option<Overview>) -> Self {
        self.large = overview.map(|overview| {
            Box::new(Large {
                overview,
                tiles: Tiles::default(),
                window: None,
                overview_uploaded: false,
                job: None,
            })
        });
        self
    }

    /// Every image that may hold a texture.
    pub(super) fn images(&self) -> Vec<Arc<RenderImage>> {
        let mut images = vec![self.full.clone()];
        if let Some(large) = &self.large {
            images.push(large.overview.image.clone());
            images.extend(large.tiles.images());
        }
        images
    }
}

fn logical(area: Area, scale: f64, inset: f64) -> Bounds<Pixels> {
    let at = |value: f64| px((value / scale) as f32);
    Bounds::from_corners(
        point(at(area.left + inset), at(area.top + inset)),
        point(at(area.right - inset), at(area.bottom - inset)),
    )
}

fn masked(window: &mut Window, area: Area, scale: f64, paint: impl FnOnce(&mut Window)) {
    let bounds = logical(area, scale, MASK_INSET);
    window.with_content_mask(Some(ContentMask { bounds }), paint);
}

fn paint_whole(window: &mut Window, bounds: Bounds<Pixels>, image: &Arc<RenderImage>) {
    let _ = window.paint_image(bounds, bounds, Corners::default(), image.clone(), 0, false);
}

/// The tile's inner pixels stretched over their place, its border left outside.
fn paint_tile(window: &mut Window, screen: &Screen, key: Key, image: &Arc<RenderImage>) {
    let scale = f64::from(window.scale_factor());
    let inner = screen.place(screen.grid.texel_area(key));
    let (columns, rows) = screen.grid.texels(key);
    let across = (inner.right - inner.left) / f64::from(columns);
    let down = (inner.bottom - inner.top) / f64::from(rows);
    let texture = Area {
        left: inner.left - across,
        top: inner.top - down,
        right: inner.right + across,
        bottom: inner.bottom + down,
    };
    let _ = window.paint_image(
        logical(inner, scale, 0.0),
        logical(texture, scale, 0.0),
        Corners::default(),
        image.clone(),
        0,
        false,
    );
}

impl Viewer {
    /// Paints a large picture at `target`, seen through `available`. False for the
    /// others, which are painted whole.
    pub(super) fn paint_large_image(
        &mut self,
        available: Bounds<Pixels>,
        target: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Content::Image(content) = &mut self.content else {
            return false;
        };
        let Some(large) = content.large.as_mut() else {
            return false;
        };
        let size = content.full.size(0);
        let grid = Grid {
            width: size.width.0.max(1) as u32,
            height: size.height.0.max(1) as u32,
        };
        let scale = f64::from(window.scale_factor());
        let device = |bounds: Bounds<Pixels>| Area {
            left: (f64::from(bounds.left().as_f32()) * scale).round(),
            top: (f64::from(bounds.top().as_f32()) * scale).round(),
            right: (f64::from(bounds.right().as_f32()) * scale).round(),
            bottom: (f64::from(bounds.bottom().as_f32()) * scale).round(),
        };
        let place = device(target);
        let screen = Screen {
            left: place.left,
            top: place.top,
            right: place.right,
            bottom: place.bottom,
            grid,
        };
        let Some(seen) = screen.seen(device(available)) else {
            return true;
        };

        let handle = window.window_handle();
        let mut retired = Vec::new();
        if large.window != Some(handle) {
            large.window = Some(handle);
            large.overview_uploaded = false;
            retired = large.tiles.clear();
        }
        let level = geometry::level_for(grid.width, grid.height, (place.right - place.left) as f32);
        // The overview's own upload is the whole first frame.
        let first = !large.overview_uploaded;
        large.overview_uploaded = true;
        let frame = large.tiles.plan(grid, level, seen, first);
        retired.extend(frame.retired);

        let overview = &large.overview.image;
        let cells = large.tiles.cells(grid, seen);
        if cells.is_empty() {
            paint_whole(window, logical(place, scale, 0.0), overview);
        }
        for (cell, layer) in cells {
            masked(window, screen.place(cell), scale, |window| match layer {
                Layer::Overview => paint_whole(window, logical(place, scale, 0.0), overview),
                Layer::Tiles(tiles) => {
                    for (key, image) in tiles {
                        // A tile of the previous level may reach past the cell.
                        let own = screen.place(grid.covered(key));
                        masked(window, own, scale, |window| {
                            paint_tile(window, &screen, key, image)
                        });
                    }
                }
            });
        }
        if frame.again {
            window.request_animation_frame();
        }
        retire_images(retired, cx);
        self.make_next_tile(cx);
        true
    }

    fn make_next_tile(&mut self, cx: &mut Context<Self>) {
        let Content::Image(content) = &mut self.content else {
            return;
        };
        let Some(large) = content.large.as_mut() else {
            return;
        };
        let (None, Some(key)) = (&large.job, large.tiles.next()) else {
            return;
        };
        let full = content.full.clone();
        let opaque = large.overview.opaque;
        let size = full.size(0);
        let grid = Grid {
            width: size.width.0.max(1) as u32,
            height: size.height.0.max(1) as u32,
        };
        let shown = full.id;
        let work = cx.background_executor().spawn(async move {
            let region = grid.region(key);
            let pixels = level_region(source(&full, opaque)?, key.level, region);
            render_image(region.width, region.height, pixels)
        });
        large.job = Some(cx.spawn(async move |this, cx| {
            let tile = work.await;
            let _ = this.update(cx, |this, cx| {
                let Content::Image(content) = &mut this.content else {
                    return;
                };
                if content.full.id != shown {
                    return;
                }
                let Some(large) = content.large.as_mut() else {
                    return;
                };
                large.job = None;
                // A failed tile leaves the overview there, and is not asked again
                // before the next frame.
                let Some(tile) = tile else {
                    return;
                };
                crate::memory_diagnostics::track(&tile, crate::memory_diagnostics::State::Shown);
                if large.tiles.add(key, tile) {
                    cx.notify();
                }
                this.make_next_tile(cx);
            });
        }));
    }
}
