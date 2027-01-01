//! Assets belong to visible cards, not to every path visited during the session.
use super::GridThumbnailAsset;
use crate::preview_disk::Detail;
use gpui::{
    App, Context, Entity, Global, ImageCacheError, RenderImage, SharedString, Task, Window,
};
use oxyde_platform_api::models::{FileEntry, FileStamp};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Source {
    pub(super) path: SharedString,
    pub(super) stamp: Option<FileStamp>,
    pub(super) audio: bool,
    pub(super) size: u64,
    pub(super) modified: u64,
    pub(super) detail: Detail,
    generation: u64,
}

impl Source {
    pub(super) fn for_file(file: &FileEntry) -> Self {
        Self {
            path: file.path.clone().into(),
            stamp: file.content_stamp.clone(),
            audio: super::is_audio(file),
            size: file.size,
            modified: file.modified,
            detail: Detail::Grid,
            generation: 0,
        }
    }

    pub(super) fn detailed(&self, detail: Detail) -> Self {
        Self {
            detail,
            ..self.clone()
        }
    }
}

#[derive(Default)]
struct Entry {
    cards: usize,
    image: Option<Weak<RenderImage>>,
    failed: bool,
}

#[derive(Default)]
struct Owners {
    sources: HashMap<Source, Entry>,
    generation: u64,
}
impl Global for Owners {}

impl Owners {
    fn shares_image(&self, image: &Arc<RenderImage>) -> bool {
        let image = Arc::downgrade(image);
        self.sources.values().any(|entry| {
            entry
                .image
                .as_ref()
                .is_some_and(|other| Weak::ptr_eq(other, &image))
        })
    }
    fn retain(&mut self, source: Source) {
        self.sources.entry(source).or_default().cards += 1;
    }

    fn release(&mut self, source: &Source) -> Option<Entry> {
        let entry = self.sources.get_mut(source)?;
        if entry.cards > 1 {
            entry.cards -= 1;
            return None;
        }
        self.sources.remove(source)
    }

    fn loaded(&mut self, source: &Source, image: &Arc<RenderImage>) {
        if let Some(entry) = self.sources.get_mut(source) {
            entry.image = Some(Arc::downgrade(image));
        }
    }

    fn take_image(&mut self, source: &Source) -> Option<Arc<RenderImage>> {
        self.sources.get_mut(source)?.image.take()?.upgrade()
    }

    /// The sources shown whose loading failed, no longer marked so.
    fn take_failed(&mut self) -> Vec<Source> {
        self.sources
            .iter_mut()
            .filter_map(|(source, entry)| std::mem::take(&mut entry.failed).then(|| source.clone()))
            .collect()
    }

    fn reset(&mut self) -> Vec<Source> {
        // Live leases still own the old keys until rebinding or release. Never
        // let their release remove a newly loaded generation of the same path.
        self.generation = self.generation.wrapping_add(1);
        self.sources.keys().cloned().collect()
    }
}

/// Lets go of one card's hold on `source`. The last one removes its asset and gets its
/// image, to drop from the atlas once nothing shows it.
fn let_go(source: &Source, cx: &mut App) -> Option<Arc<RenderImage>> {
    let entry = cx.default_global::<Owners>().release(source)?;
    // Upgrade before removing the cache's last strong image reference.
    let image = entry.image.and_then(|image| image.upgrade());
    cx.remove_asset::<GridThumbnailAsset>(source);
    image
}

/// Drops `image` from the atlas unless another source's card still has it.
fn drop_unshared(image: Arc<RenderImage>, window: Option<&mut Window>, cx: &mut App) {
    if !cx.default_global::<Owners>().shares_image(&image) {
        cx.drop_image(image, window);
    }
}

fn release(source: &Source, window: Option<&mut Window>, cx: &mut App) {
    if let Some(image) = let_go(source, cx) {
        drop_unshared(image, window, cx);
    }
}

/// A file modified this recently may still be written, by a copy or the program saving
/// it: its thumbnail waits, as a partial file fails or shows a part of itself, and each
/// listing refreshed during the write would start another.
const SETTLE_MS: u64 = 1500;

/// How long the revision modified at `modified` (milliseconds since the epoch) still
/// waits at `now`. A date ahead of the clock does not hold the thumbnail back.
fn settling(modified: u64, now: u64) -> Option<Duration> {
    let age = now.checked_sub(modified)?;
    (age < SETTLE_MS).then(|| Duration::from_millis(SETTLE_MS - age))
}

/// What a card shows for a revision whose loading has ended.
#[derive(Clone)]
enum Shown {
    Image(Arc<RenderImage>),
    Icon,
}

fn same_image(shown: &Option<Shown>, image: &Arc<RenderImage>) -> bool {
    matches!(shown, Some(Shown::Image(other)) if Arc::ptr_eq(other, image))
}

struct CardLease {
    source: Source,
    /// What `source` shows, once its loading has ended.
    outcome: Option<Shown>,
    /// What an earlier revision showed, kept while `source` loads or settles, so that a
    /// file being written or replaced does not blink to an empty card at each listing.
    kept: Option<Shown>,
    /// When the settling revision is due, and the render that loads it then.
    wake: Option<(Instant, Task<()>)>,
}

impl CardLease {
    fn new(source: Source, cx: &mut Context<Self>) -> Self {
        cx.default_global::<Owners>().retain(source.clone());
        cx.on_release(|lease: &mut Self, cx| {
            release(&lease.source, None, cx);
            for shown in [lease.outcome.take(), lease.kept.take()] {
                if let Some(Shown::Image(image)) = shown {
                    drop_unshared(image, None, cx);
                }
            }
        })
        .detach();
        Self {
            source,
            outcome: None,
            kept: None,
            wake: None,
        }
    }

    fn bind(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        if self.source == source {
            return;
        }
        cx.default_global::<Owners>().retain(source.clone());
        let old = std::mem::replace(&mut self.source, source);
        let released = let_go(&old, cx);
        // A revision still loading leaves what was kept before it.
        if let Some(outcome) = self.outcome.take() {
            self.keep(Some(outcome), window, cx);
        }
        if let Some(image) = released {
            if !same_image(&self.kept, &image) {
                drop_unshared(image, Some(window), cx);
            }
        }
    }

    /// Replaces what is kept, dropping a kept image nothing shows any more.
    fn keep(&mut self, shown: Option<Shown>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Shown::Image(image)) = std::mem::replace(&mut self.kept, shown) {
            if !same_image(&self.kept, &image) && !same_image(&self.outcome, &image) {
                drop_unshared(image, Some(window), cx);
            }
        }
    }

    /// `source` has loaded or failed: it shows from now on, and nothing older is kept.
    fn ended(&mut self, outcome: Shown, window: &mut Window, cx: &mut Context<Self>) {
        if self.outcome.is_none() {
            self.outcome = Some(outcome);
            self.keep(None, window, cx);
        }
    }

    /// Renders again once the settling revision is due.
    fn wake_in(&mut self, wait: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let due = Instant::now() + wait;
        if self.wake.as_ref().is_some_and(|(at, _)| *at >= due) {
            return;
        }
        let task = cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(wait).await;
            let _ = cx.update(|window, _| window.refresh());
        });
        self.wake = Some((due, task));
    }
}

type Loaded = Option<Result<Arc<RenderImage>, ImageCacheError>>;

fn loaded_as(shown: Shown) -> Result<Arc<RenderImage>, ImageCacheError> {
    match shown {
        Shown::Image(image) => Ok(image),
        // The card's icon, through the image's fallback.
        Shown::Icon => Err(ImageCacheError::Asset("no thumbnail".into())),
    }
}

/// The thumbnail of `source` for the card `owner` names. A revision modified moments
/// ago waits until it settles; until a revision has loaded, the card keeps what the one
/// before it showed.
pub(super) fn thumbnail(
    source: &Source,
    owner: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Loaded {
    let mut source = source.clone();
    source.generation = cx.default_global::<Owners>().generation;
    // GPUI drops this entity when its element disappears from successive frames,
    // including scroll, tab/pane closure, details view and disabled thumbnails.
    let lease: Entity<CardLease> = window.use_keyed_state(owner.clone(), cx, |_, cx| {
        CardLease::new(source.clone(), cx)
    });
    lease.update(cx, |lease, cx| lease.bind(source.clone(), window, cx));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    if let Some(wait) = settling(source.modified, now) {
        let kept = lease.update(cx, |lease, cx| {
            lease.wake_in(wait, window, cx);
            // Its icon then stays while it loads, rather than an empty card.
            lease.kept.get_or_insert(Shown::Icon).clone()
        });
        return Some(loaded_as(kept));
    }
    let result = window.use_asset::<GridThumbnailAsset>(&source, cx);
    match &result {
        Some(Ok(image)) => {
            cx.default_global::<Owners>().loaded(&source, image);
            let shown = Shown::Image(image.clone());
            lease.update(cx, |lease, cx| lease.ended(shown, window, cx));
        }
        Some(Err(_)) => {
            if let Some(entry) = cx.default_global::<Owners>().sources.get_mut(&source) {
                entry.failed = true;
            }
            lease.update(cx, |lease, cx| lease.ended(Shown::Icon, window, cx))
        }
        None => {
            if let Some(kept) = lease.read(cx).kept.clone() {
                return Some(loaded_as(kept));
            }
        }
    }
    result
}

/// Whether no thumbnail could be made of `source`, rather than being awaited.
pub(super) fn failed(source: &Source, cx: &mut App) -> bool {
    let owners = cx.default_global::<Owners>();
    let mut source = source.clone();
    source.generation = owners.generation;
    owners
        .sources
        .get(&source)
        .is_some_and(|entry| entry.failed)
}

fn evict(source: &Source, cx: &mut App) {
    let image = cx.default_global::<Owners>().take_image(source);
    cx.remove_asset::<GridThumbnailAsset>(source);
    if let Some(image) = image {
        drop_unshared(image, None, cx);
    }
}

/// A refresh asked for: the thumbnails that failed are made again, and the gallery
/// guesses the shape of their cards again. A card still on screen would otherwise keep
/// its failed asset, and fail the gallery's picture at once.
pub(crate) fn retry_failed_thumbnails(cx: &mut App) {
    crate::gallery::shapes::forget_failures();
    for source in cx.default_global::<Owners>().take_failed() {
        cx.remove_asset::<GridThumbnailAsset>(&source);
    }
}

pub(crate) fn clear_grid_thumbnails(cx: &mut App) {
    crate::audio_covers::clear();
    crate::gallery::shapes::forget_failures();
    let sources = cx.default_global::<Owners>().reset();
    for source in sources {
        crate::components::tooltip::invalidate_media_preview(&source.path, cx);
        evict(&source, cx);
    }
}

#[cfg(test)]
#[path = "tests/lifetimes.rs"]
mod tests;
