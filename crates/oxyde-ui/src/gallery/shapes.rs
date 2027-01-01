//! The proportions of the pictures seen in this session, guessed until they are known: from
//! the header of the file (`measuring`), then from its thumbnail, which has the last word.
use crate::components::icons::{get_preview_type, PreviewType};
use oxyde_platform_api::models::FileEntry;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// How a card of the gallery is cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    /// Filled by its picture: width over height.
    Picture(f32),
    /// The grid's card, with its icon and its name.
    Card,
}

/// Beyond these, a panorama would be a thread and a long capture would take whole screens:
/// their middle fills the card.
const NARROWEST: f32 = 0.4;
const WIDEST: f32 = 3.0;
/// Smaller pictures, mostly icons, would only be blurred by filling a column.
const SMALLEST_SIDE: u32 = 128;
/// Thumbnails are rounded to whole pixels: a card does not move for so little.
const TOLERANCE: f32 = 0.03;
const MAX_KNOWN: usize = 1_000_000;

impl Shape {
    pub(super) fn of(width: u32, height: u32) -> Self {
        if width.max(height) < SMALLEST_SIDE || width.min(height) == 0 {
            return Self::Card;
        }
        Self::Picture((width as f32 / height as f32).clamp(NARROWEST, WIDEST))
    }

    fn differs(self, other: Self) -> bool {
        match (self, other) {
            (Self::Picture(a), Self::Picture(b)) => (a / b - 1.0).abs() > TOLERANCE,
            _ => self != other,
        }
    }
}

/// A revision of a file: another one may have other proportions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    file: u64,
    /// The same once renamed, moved or copied.
    content: u64,
}

impl Key {
    pub(crate) fn of(file: &FileEntry) -> Self {
        let hash = |value: &dyn Fn(&mut DefaultHasher)| {
            let mut hasher = DefaultHasher::new();
            value(&mut hasher);
            hasher.finish()
        };
        let revision = (file.size, file.modified);
        Self {
            file: hash(&|hasher| (&file.path, revision).hash(hasher)),
            content: hash(&|hasher| revision.hash(hasher)),
        }
    }
}

#[derive(Default)]
struct Known {
    files: HashMap<u64, Shape>,
    /// A better guess than the usual proportions: two pictures seldom weigh the same.
    contents: HashMap<u64, Shape>,
    /// The files shown as a card because their thumbnail could not be made, each with
    /// its content: the reason may have passed.
    failed: HashMap<u64, u64>,
    revision: u64,
}

impl Known {
    fn insert(&mut self, key: Key, shape: Shape) {
        if self.files.len() >= MAX_KNOWN {
            self.files.clear();
            self.contents.clear();
            self.failed.clear();
        }
        self.files.insert(key.file, shape);
        self.contents.insert(key.content, shape);
    }

    fn get(&self, key: Key) -> Option<Shape> {
        let guess = || self.contents.get(&key.content);
        self.files.get(&key.file).or_else(guess).copied()
    }
}

thread_local! {
    // Read by layout and hit testing, all on the UI thread, as the grid's size is.
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Changes with what layouts are made from.
pub(super) fn revision() -> u64 {
    KNOWN.with_borrow(|known| known.revision)
}

/// Whether the file named `name` is a song that may hold a cover: the formats whose tags a
/// worker reads.
pub(crate) fn is_song(name: &str) -> bool {
    const TAGGED: [&str; 16] = [
        "mp3", "mp2", "flac", "m4a", "m4b", "aac", "ogg", "oga", "opus", "spx", "wav", "aiff",
        "aif", "aifc", "ape", "wv",
    ];
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        TAGGED
            .iter()
            .any(|tagged| extension.eq_ignore_ascii_case(tagged))
    })
}

/// Whether a picture can fill the card of `file`: photos, videos and songs that have
/// thumbnails. Drawings and icons keep the grid's card, as do the pages of documents.
pub(crate) fn has_picture(file: &FileEntry) -> bool {
    let drawing = || {
        file.name.rsplit_once('.').is_some_and(|(_, extension)| {
            ["svg", "ico"]
                .iter()
                .any(|drawing| extension.eq_ignore_ascii_case(drawing))
        })
    };
    !file.is_dir
        && (is_song(&file.name)
            || matches!(
                get_preview_type(&file.name),
                PreviewType::Image | PreviewType::Video
            ))
        && !drawing()
        && crate::components::file_list::supports_thumbnail(file)
}

pub(crate) fn shape(file: &FileEntry) -> Shape {
    if !has_picture(file) {
        return Shape::Card;
    }
    KNOWN
        .with_borrow(|known| known.get(Key::of(file)))
        .unwrap_or_else(|| match get_preview_type(&file.name) {
            PreviewType::Video => Shape::Picture(16.0 / 9.0),
            PreviewType::Audio => Shape::Picture(1.0),
            _ => Shape::Picture(4.0 / 3.0),
        })
}

pub(super) fn is_known(key: Key) -> bool {
    KNOWN.with_borrow(|known| known.files.contains_key(&key.file))
}

/// Learns the shapes read in a batch of files. Layouts follow at `publish`.
pub(super) fn learn(shapes: impl IntoIterator<Item = (Key, Shape)>) {
    KNOWN.with_borrow_mut(|known| {
        for (key, shape) in shapes {
            // A thumbnail loaded meanwhile knows better.
            if !known.files.contains_key(&key.file) {
                known.insert(key, shape);
            }
        }
    });
}

pub(super) fn publish() {
    KNOWN.with_borrow_mut(|known| known.revision += 1);
}

/// Guesses again the shape of the files whose thumbnail failed, as their thumbnails are
/// asked for again: on a refresh asked for and when thumbnails are cleared.
pub(crate) fn forget_failures() {
    KNOWN.with_borrow_mut(|known| {
        if known.failed.is_empty() {
            return;
        }
        for (file, content) in std::mem::take(&mut known.failed) {
            known.files.remove(&file);
            known.contents.remove(&content);
        }
        known.revision += 1;
    });
}

/// What the thumbnail of a file showed, `None` without one. Whether its card changes shape.
pub(crate) fn correct(file: Key, size: Option<(u32, u32)>, guessed: Shape) -> bool {
    let shape = size.map_or(Shape::Card, |(width, height)| Shape::of(width, height));
    KNOWN.with_borrow_mut(|known| {
        let changed = shape.differs(known.get(file).unwrap_or(guessed));
        if changed || !known.files.contains_key(&file.file) {
            known.insert(file, shape);
        }
        if size.is_some() {
            known.failed.remove(&file.file);
        } else {
            known.failed.insert(file.file, file.content);
        }
        known.revision += u64::from(changed);
        changed
    })
}

#[cfg(test)]
#[path = "tests/shapes.rs"]
mod tests;
