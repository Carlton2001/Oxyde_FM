//! Complete PDFs: every page box is laid out from the known page sizes, and an
//! open worker session renders only the pages near the viewport. Requests for
//! pages that leave the view before rendering are skipped, so jumping to the
//! end of a long document does not wait for the pages in between. Where the
//! platform tells where characters sit, a shown page's text follows its pixels,
//! for selection.
use super::{content::Content, Viewer};
use crate::platform::PdfSession;
use gpui::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// Decoded pages kept around the visible range (about 16 MiB each at most).
const MAX_PAGES: usize = 6;
/// The same where more pages than that are on screen at once: wide pages in a
/// narrow and tall view.
const MAX_SHOWN_PAGES: usize = 12;
const SKIPPED: &str = "PDF page left the view";

mod layout;
mod selection;
mod view;

/// The pages on screen, as `view` lays them out, with one more on each side. The
/// range must fit the cache or pages evict each other in a loop.
fn visible_range(
    sizes: &[(f32, f32)],
    top: usize,
    offset: f32,
    (width, height): (f32, f32),
    rem: f32,
) -> std::ops::Range<usize> {
    // Before the first layout the view has no size: the first pages are enough.
    let mut covered = -offset;
    let mut shown = 1;
    for (page_width, page_height) in sizes.iter().skip(top).take(MAX_SHOWN_PAGES - 2) {
        let across = (width - 2.0 * rem).min(page_width * 2.0).max(0.0);
        covered += across * page_height / page_width.max(1.0) + 0.75 * rem;
        if covered >= height || height <= 0.0 {
            break;
        }
        shown += 1;
    }
    let shown = shown.min(MAX_SHOWN_PAGES - 2);
    top.saturating_sub(1)..top + shown + 1
}

pub(super) struct Pdf {
    path: String,
    session: Arc<Mutex<Box<dyn PdfSession<image::RgbaImage>>>>,
    pub(super) sizes: Vec<(f32, f32)>,
    pub(super) pages: HashMap<usize, Arc<RenderImage>>,
    /// Requested pages and their cancellation flags.
    pending: HashMap<usize, Arc<AtomicBool>>,
    pub(super) failed: HashSet<usize>,
    /// Laid-out text of decoded pages, when `selectable`.
    pub(super) texts: HashMap<usize, Arc<layout::PageText>>,
    pending_texts: HashMap<usize, Arc<AtomicBool>>,
    pub(super) selectable: bool,
    pub(super) selection: selection::State,
    recent: VecDeque<usize>,
    visible: std::ops::Range<usize>,
    pub(super) list: ListState,
}

impl Pdf {
    pub(super) fn retire(self, jobs: &mut super::deletion::Jobs, cx: &mut App) {
        let completion = jobs.register(&self.path);
        let session = self.session.clone();
        // List state stays on the UI thread. Keep a session reference until
        // its native worker can be closed in the background.
        drop(self);
        cx.background_executor()
            .spawn(async move {
                match session.lock() {
                    Ok(mut session) => {
                        if let Err(error) = session.close() {
                            log::warn!("Viewer PDF close failed: {error}");
                        }
                    }
                    Err(error) => {
                        log::warn!("Viewer PDF session unavailable during close: {error}")
                    }
                }
                drop(session);
                drop(completion);
            })
            .detach();
    }

    fn cancel_page(&mut self, index: usize) {
        for pending in [&mut self.pending, &mut self.pending_texts] {
            if let Some(cancelled) = pending.remove(&index) {
                cancelled.store(true, Ordering::Release);
            }
        }
    }

    fn finish_request(&mut self, index: usize, request: &Arc<AtomicBool>) -> bool {
        if !self
            .pending
            .get(&index)
            .is_some_and(|pending| Arc::ptr_eq(pending, request))
        {
            return false;
        }
        self.pending.remove(&index);
        true
    }

    fn touch_page(&mut self, index: usize) -> Vec<Arc<RenderImage>> {
        self.recent.retain(|page| *page != index);
        self.recent.push_back(index);
        let mut evicted = Vec::new();
        let capacity = self.visible.len().clamp(MAX_PAGES, MAX_SHOWN_PAGES);
        while self.recent.len() > capacity {
            if let Some(page) = self.recent.pop_front() {
                self.cancel_page(page);
                self.texts.remove(&page);
                evicted.extend(self.pages.remove(&page));
            }
        }
        evicted
    }

    /// Snapshot taken by the Viewer's render, before the list lays out: GPUI
    /// keeps the list state borrowed while it calls the item renderer.
    pub(super) fn update_visible(&mut self, rem: Pixels) {
        let top = self.list.logical_scroll_top();
        let viewport = self.list.viewport_bounds().size;
        self.visible = visible_range(
            &self.sizes,
            top.item_ix,
            top.offset_in_item.as_f32(),
            (viewport.width.as_f32(), viewport.height.as_f32()),
            rem.as_f32(),
        );
        let visible = self.visible.clone();
        for pending in [&mut self.pending, &mut self.pending_texts] {
            pending.retain(|index, cancelled| {
                let keep = visible.contains(index);
                if !keep {
                    cancelled.store(true, Ordering::Release);
                }
                keep
            });
        }
        // Pages record where they are drawn again in this frame.
        self.selection.frames.borrow_mut().clear();
    }

    pub(super) fn images(&self) -> impl Iterator<Item = Arc<RenderImage>> + '_ {
        self.pages.values().cloned()
    }
}

impl Drop for Pdf {
    fn drop(&mut self) {
        // A blocking request already running can finish; queued requests must
        // not keep rendering an obsolete document after its Viewer closes.
        for cancelled in self
            .pending
            .values()
            .chain(self.pending_texts.values())
            .chain(&self.selection.copying)
        {
            cancelled.store(true, Ordering::Release);
        }
    }
}

impl Viewer {
    pub(super) fn load_pdf(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        let source_path = path.clone();
        let work = self.load_work(move || {
            crate::platform::platform().open_pdf_session(std::path::Path::new(&path))
        });
        self.finish(
            generation,
            work,
            move |session| {
                let sizes = session.sizes().to_vec();
                let selectable = session.has_text();
                Content::Pdf(Pdf {
                    path: source_path,
                    session: Arc::new(Mutex::new(session)),
                    // Page boxes are measured up front; only nearby pages are decoded.
                    list: ListState::new(sizes.len(), ListAlignment::Top, px(800.0)).measure_all(),
                    sizes,
                    pages: HashMap::new(),
                    pending: HashMap::new(),
                    failed: HashSet::new(),
                    texts: HashMap::new(),
                    pending_texts: HashMap::new(),
                    selectable,
                    selection: Default::default(),
                    recent: VecDeque::new(),
                    visible: 0..2,
                })
            },
            cx,
        );
    }

    /// Called while laying out a page box; renders it when it is near the
    /// viewport and evicts distant pages.
    pub(super) fn request_pdf_page(&mut self, index: usize, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Content::Pdf(pdf) = &mut self.content else {
            return;
        };
        if !pdf.visible.contains(&index) {
            return;
        }
        let evicted = pdf.touch_page(index);
        super::content::retire_images(evicted, cx);
        // The text follows the pixels, which show first.
        if pdf.pages.contains_key(&index) {
            if pdf.selectable
                && !pdf.texts.contains_key(&index)
                && !pdf.pending_texts.contains_key(&index)
            {
                self.request_pdf_text(index, cx);
            }
            return;
        }
        if pdf.pending.contains_key(&index) || pdf.failed.contains(&index) {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        pdf.pending.insert(index, cancelled.clone());
        let request = cancelled.clone();
        let session = pdf.session.clone();
        let completion = self.jobs.register(&pdf.path);
        // The session serializes rendering; this job only waits on its own page.
        let work = cx.background_executor().spawn(async move {
            let result = (|| {
                let mut session = session
                    .lock()
                    .map_err(|_| "PDF session unavailable".to_string())?;
                if cancelled.load(Ordering::Acquire) {
                    return Err(SKIPPED.to_string());
                }
                let image = session
                    .page(index as u32)
                    .map_err(|error| error.to_string())?;
                // Bounded by the page cache, not by the tooltips' shared pixel budget:
                // hovering files must never make visible pages fail.
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
                crate::memory_diagnostics::track(&image, crate::memory_diagnostics::State::Decoded);
                Ok(image)
            })();
            // Close the final session/worker before releasing the deletion fence.
            drop(session);
            drop(completion);
            result
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Content::Pdf(pdf) = &mut this.content else {
                    return;
                };
                // A page may leave the viewport and be requested again while
                // its previous decode finishes. That old result owns no new request.
                if !pdf.finish_request(index, &request) {
                    return;
                }
                match result {
                    // A page scrolled far away meanwhile is not retained.
                    Ok(image) if pdf.recent.contains(&index) => {
                        crate::memory_diagnostics::track(
                            &image,
                            crate::memory_diagnostics::State::Shown,
                        );
                        pdf.pages.insert(index, image);
                    }
                    // Unpublished pixels never entered the atlas and drop here.
                    Ok(_) => {}
                    Err(error) if error == SKIPPED => {}
                    Err(error) => {
                        log::warn!("Viewer could not render PDF page {index}: {error}");
                        pdf.failed.insert(index);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Viewer {
    /// Lays out a shown page's text for selection, in the background.
    fn request_pdf_text(&mut self, index: usize, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Content::Pdf(pdf) = &mut self.content else {
            return;
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        pdf.pending_texts.insert(index, cancelled.clone());
        let request = cancelled.clone();
        let session = pdf.session.clone();
        let completion = self.jobs.register(&pdf.path);
        let work = cx.background_executor().spawn(async move {
            let result = (|| {
                let mut session = session
                    .lock()
                    .map_err(|_| "PDF session unavailable".to_string())?;
                if cancelled.load(Ordering::Acquire) {
                    return Err(SKIPPED.to_string());
                }
                let page = session
                    .text(index as u32)
                    .map_err(|error| error.to_string())?;
                Ok(Arc::new(layout::PageText::from(page)))
            })();
            drop(session);
            drop(completion);
            result
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Content::Pdf(pdf) = &mut this.content else {
                    return;
                };
                if !pdf
                    .pending_texts
                    .get(&index)
                    .is_some_and(|pending| Arc::ptr_eq(pending, &request))
                {
                    return;
                }
                pdf.pending_texts.remove(&index);
                let text = match result {
                    Err(error) if error == SKIPPED => return,
                    Ok(text) => text,
                    // Kept empty, so the page is not asked again while shown.
                    Err(error) => {
                        log::warn!("Viewer could not read the text of PDF page {index}: {error}");
                        Arc::new(crate::platform::PdfPageText::default().into())
                    }
                };
                if pdf.recent.contains(&index) {
                    pdf.texts.insert(index, text);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/pdf_lifetimes.rs"]
mod lifetime_tests;
