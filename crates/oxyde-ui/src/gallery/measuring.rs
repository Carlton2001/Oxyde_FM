//! Reads the proportions of a pane's pictures in their headers, in the background and from
//! what it shows outwards, so that cards take their place before their thumbnails are made.
use super::shapes::{self, Key, Shape};
use super::Gallery;
use crate::app::OxydeApp;
use crate::date_groups::DisplayRow;
use gpui::{Context, Task};
use oxyde_platform_api::models::FileEntry;
use oxyde_preview::utils::picture_size::{
    self,
    cover::{self, Cover},
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Enough for a screen or two: these cards are in view, waiting.
const FIRST_BATCH: usize = 48;
const BATCH: usize = 256;
/// Each file then takes longer than a thumbnail is worth waiting for, on a server or an old
/// disk: only those about to show are read.
const SLOW: Duration = Duration::from_millis(20);
const AHEAD: usize = 200;
const BEHIND: usize = 50;
/// Every layout moves cards out of view: they get rarer in a folder that takes long.
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_millis(1000);

/// The pictures of a pane left to read. A copy of a tab reads its own.
#[derive(Default)]
pub(crate) struct Measuring(RefCell<Option<Pass>>);

impl Clone for Measuring {
    fn clone(&self) -> Self {
        Self::default()
    }
}

struct Pass {
    rows: Arc<Vec<DisplayRow>>,
    left: Rc<Left>,
    _task: Task<()>,
}

#[derive(Default)]
struct Left {
    /// Positions in the display order, with their files, in that order.
    files: RefCell<Vec<(usize, Key, String)>>,
    /// The position of the first card in view.
    shown: Cell<usize>,
    slow: Cell<bool>,
    reading: Cell<bool>,
}

impl Left {
    /// The next files to read, from the cards in view on, then before them.
    fn take(&self, count: usize) -> Vec<(Key, String)> {
        let mut files = self.files.borrow_mut();
        let shown = self.shown.get();
        let at = |position: usize| files.partition_point(|(place, ..)| *place < position);
        let (from, to) = if self.slow.get() {
            (at(shown.saturating_sub(BEHIND)), at(shown + AHEAD))
        } else {
            (0, files.len())
        };
        let next = at(shown).min(to);
        let range = if next < to {
            next..to.min(next + count)
        } else {
            to.saturating_sub(count).max(from)..to
        };
        files
            .drain(range)
            .filter(|(_, key, _)| !shapes::is_known(*key))
            .map(|(_, key, path)| (key, path))
            .collect()
    }

    fn has_next(&self) -> bool {
        let files = self.files.borrow();
        let shown = self.shown.get();
        files.iter().any(|(place, ..)| {
            !self.slow.get() || (*place + BEHIND >= shown && *place < shown + AHEAD)
        })
    }
}

/// What a header can be read of without fetching the file from a device or a cloud.
fn is_readable(file: &FileEntry) -> bool {
    shapes::has_picture(file) && !crate::portable_previews::on_device(&file.path)
}

fn read(path: &str) -> Option<Shape> {
    let song = shapes::is_song(path);
    let path = oxyde_core::utils::path_text::decode(path);
    // A phone would send the whole file, and nothing else meanwhile.
    if crate::platform::platform().device_root(&path).is_some() {
        return None;
    }
    let mut file = oxyde_core::utils::open_regular::open_regular(&path).ok()?;
    if song {
        return cover::read(&mut file).map(|cover| match cover {
            Cover::Sized(width, height) => Shape::of(width, height),
            Cover::Missing => Shape::Card,
        });
    }
    picture_size::read(&mut file).map(|(width, height)| Shape::of(width, height))
}

impl Measuring {
    /// Goes on with the pictures of a pane, `shown` being the first card in view.
    pub(crate) fn follow(
        &self,
        gallery: &Gallery,
        files: &[FileEntry],
        shown: usize,
        cx: &mut Context<OxydeApp>,
    ) {
        let mut pass = self.0.borrow_mut();
        if let Some(pass) = pass
            .as_mut()
            .filter(|pass| Arc::ptr_eq(&pass.rows, &gallery.rows))
        {
            pass.left.shown.set(shown);
            if !pass.left.reading.get() && pass.left.has_next() {
                pass._task = start(pass.left.clone(), cx);
            }
            return;
        }
        let left = gallery
            .places
            .iter()
            .enumerate()
            .filter(|(_, place)| place.picture && is_readable(&files[place.index]))
            .map(|(position, place)| {
                let file = &files[place.index];
                (position, Key::of(file), file.path.clone())
            })
            .filter(|(_, key, _)| !shapes::is_known(*key))
            .collect();
        let left = Rc::new(Left {
            files: RefCell::new(left),
            shown: Cell::new(shown),
            ..Default::default()
        });
        *pass = Some(Pass {
            rows: gallery.rows.clone(),
            _task: start(left.clone(), cx),
            left,
        });
    }
}

fn start(left: Rc<Left>, cx: &mut Context<OxydeApp>) -> Task<()> {
    left.reading.set(true);
    cx.spawn(async move |this, cx| {
        let mut count = FIRST_BATCH;
        let mut pause = Duration::ZERO;
        let mut published = Instant::now();
        let mut unpublished = false;
        while left.has_next() {
            let batch = left.take(count);
            if batch.is_empty() {
                continue;
            }
            let read_files = batch.len() as u32;
            let (found, took) = cx
                .background_executor()
                .spawn(async move {
                    let started = Instant::now();
                    let found: Vec<_> = batch
                        .iter()
                        .filter_map(|(key, path)| Some((*key, read(path)?)))
                        .collect();
                    (found, started.elapsed())
                })
                .await;
            left.slow.set(took / read_files > SLOW);
            unpublished |= !found.is_empty();
            shapes::learn(found);
            // A slow batch stays short: the cards in view may have changed since.
            count = if left.slow.get() { FIRST_BATCH } else { BATCH };
            if unpublished && published.elapsed() >= pause {
                shapes::publish();
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
                unpublished = false;
                published = Instant::now();
                pause = (pause * 2).clamp(FIRST_PAUSE, LONGEST_PAUSE);
            }
        }
        left.reading.set(false);
        if unpublished {
            shapes::publish();
            let _ = this.update(cx, |_, cx| cx.notify());
        }
    })
}

#[cfg(test)]
#[path = "tests/measuring.rs"]
mod tests;
