//! Which tiles to make, keep, upload and show, without anything of the window.
use super::geometry::{Area, Grid, Key, Range};
use gpui::RenderImage;
use std::{collections::HashMap, sync::Arc};

pub(super) struct Tile {
    pub(super) image: Arc<RenderImage>,
    /// Already painted in this window: painting it again costs nothing.
    uploaded: bool,
}

#[derive(Default)]
pub(super) struct Tiles {
    ready: HashMap<Key, Tile>,
    /// Visible tiles of the level shown.
    current: Option<Range>,
    /// Level left, shown until the current one is complete, and its visible tiles.
    previous: Option<Range>,
    /// Visible tiles still to make, the nearest to the center first.
    wanted: Vec<Key>,
}

/// What a frame has to do.
pub(super) struct Frame {
    /// Images to give back.
    pub(super) retired: Vec<Arc<RenderImage>>,
    /// Another frame has something to upload.
    pub(super) again: bool,
}

impl Tiles {
    /// Plans a frame showing `seen`, a rectangle of the source, at `level`. At most
    /// one tile is marked for upload, none when `spent`: something else was uploaded.
    pub(super) fn plan(
        &mut self,
        grid: Grid,
        level: Option<u32>,
        seen: Area,
        mut spent: bool,
    ) -> Frame {
        let Some(level) = level else {
            return Frame {
                retired: self.clear(),
                again: false,
            };
        };
        let range = grid.range(level, seen);
        if let Some(left) = self.current.filter(|left| left.level != level) {
            if self.shows_level(left.level) {
                self.previous = Some(left);
            }
        }
        self.current = Some(range);
        if let Some(previous) = self.previous {
            self.previous = (previous.level != level).then(|| grid.range(previous.level, seen));
        }

        let mut keys: Vec<Key> = range.keys().collect();
        let center = (
            (seen.left + seen.right) / 2.0,
            (seen.top + seen.bottom) / 2.0,
        );
        let distance = |key: &Key| {
            let area = grid.covered(*key);
            let x = (area.left + area.right) / 2.0 - center.0;
            let y = (area.top + area.bottom) / 2.0 - center.1;
            x * x + y * y
        };
        keys.sort_by(|a, b| distance(a).total_cmp(&distance(b)));

        let mut again = false;
        let mut complete = true;
        self.wanted.clear();
        for key in keys {
            match self.ready.get_mut(&key) {
                Some(tile) if tile.uploaded => {}
                Some(tile) if !spent => {
                    tile.uploaded = true;
                    spent = true;
                }
                Some(_) => {
                    again = true;
                    complete = false;
                }
                None => {
                    self.wanted.push(key);
                    complete = false;
                }
            }
        }
        if complete {
            self.previous = None;
        }
        let retired = self.retire();
        Frame { retired, again }
    }

    fn shows_level(&self, level: u32) -> bool {
        self.ready
            .iter()
            .any(|(key, tile)| key.level == level && tile.uploaded)
    }

    /// Within one tile of what is visible, at the current or the previous level.
    fn keeps(&self, key: Key) -> bool {
        [self.current, self.previous]
            .iter()
            .flatten()
            .any(|range| range.widened().contains(key))
    }

    fn retire(&mut self) -> Vec<Arc<RenderImage>> {
        let gone: Vec<Key> = self
            .ready
            .keys()
            .copied()
            .filter(|key| !self.keeps(*key))
            .collect();
        gone.iter()
            .filter_map(|key| self.ready.remove(key))
            .map(|tile| tile.image)
            .collect()
    }

    /// Gives every tile back: none is needed, or the window changed.
    pub(super) fn clear(&mut self) -> Vec<Arc<RenderImage>> {
        self.current = None;
        self.previous = None;
        self.wanted.clear();
        self.ready.drain().map(|(_, tile)| tile.image).collect()
    }

    /// The tile to make now, if any is still wanted.
    pub(super) fn next(&self) -> Option<Key> {
        self.wanted.first().copied()
    }

    /// Takes a tile made in the background, unless the view left it meanwhile.
    pub(super) fn add(&mut self, key: Key, image: Arc<RenderImage>) -> bool {
        self.wanted.retain(|wanted| *wanted != key);
        if !self.keeps(key) || self.ready.contains_key(&key) {
            return false;
        }
        self.ready.insert(
            key,
            Tile {
                image,
                uploaded: false,
            },
        );
        true
    }

    /// The tiles marked for upload among the visible ones: each cell of the current
    /// level with its own tile, or those of the previous level that cover it whole,
    /// or nothing, for the overview. One layer everywhere, so that transparency is
    /// not blended twice.
    pub(super) fn cells(&self, grid: Grid, seen: Area) -> Vec<(Area, Layer<'_>)> {
        let Some(current) = self.current else {
            return Vec::new();
        };
        let uploaded = |key: &Key| self.ready.get(key).filter(|tile| tile.uploaded);
        current
            .keys()
            .map(|key| {
                let cell = grid.covered(key);
                if let Some(tile) = uploaded(&key) {
                    return (cell, Layer::Tiles(vec![(key, &tile.image)]));
                }
                let older =
                    self.previous
                        .zip(cell.intersect(&seen))
                        .and_then(|(previous, part)| {
                            grid.range(previous.level, part)
                                .keys()
                                .map(|key| uploaded(&key).map(|tile| (key, &tile.image)))
                                .collect::<Option<Vec<_>>>()
                        });
                (cell, older.map_or(Layer::Overview, Layer::Tiles))
            })
            .collect()
    }

    pub(super) fn images(&self) -> impl Iterator<Item = Arc<RenderImage>> + '_ {
        self.ready.values().map(|tile| tile.image.clone())
    }
}

/// What a cell shows.
pub(super) enum Layer<'a> {
    Overview,
    Tiles(Vec<(Key, &'a Arc<RenderImage>)>),
}

#[cfg(test)]
#[path = "tests/tiles.rs"]
mod tests;
