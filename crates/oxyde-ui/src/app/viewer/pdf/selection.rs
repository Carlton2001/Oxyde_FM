//! Selecting and copying a PDF's text. Positions are (page, character) pairs; a
//! page whose text is not laid out yet runs from 0 to `END`, so a selection can
//! start, end or be copied anywhere in the document.
use super::{layout::PageText, Pdf, SKIPPED};
use crate::app::viewer::{content::Content, text::MAX_COPY_BYTES, Viewer};
use gpui::*;
use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(super) type Position = (usize, usize);
/// A page's end, whatever its length.
const END: usize = usize::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app::viewer) struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    fn ordered(&self) -> (Position, Position) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    /// The selected characters of `page`, `END` standing for its end.
    pub(super) fn within(&self, page: usize) -> Option<Range<usize>> {
        let (start, end) = self.ordered();
        if page < start.0 || page > end.0 {
            return None;
        }
        let from = if page == start.0 { start.1 } else { 0 };
        let to = if page == end.0 { end.1 } else { END };
        (from < to).then_some(from..to)
    }
}

#[derive(Default)]
pub(in crate::app::viewer) struct State {
    pub current: Option<Selection>,
    pub dragging: bool,
    /// 1 drags by characters, 2 by words, 3 by lines.
    granularity: usize,
    /// The unit pressed first, which a drag always keeps selected.
    origin: (Position, Position),
    /// Where each page was drawn in the last frame, for hit testing.
    pub(super) frames: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// The cancellation flag of a copy still reading pages.
    pub(super) copying: Option<Arc<AtomicBool>>,
}

impl State {
    /// The selection after a press (`start`) or a drag at `at`, over `unit`: the
    /// caret, or the word or line pressed.
    fn pointed(
        &mut self,
        start: bool,
        extend: bool,
        at: Position,
        (from, to): (Position, Position),
    ) -> Selection {
        match (start, self.current) {
            (true, Some(current)) if extend => {
                // A drag after it keeps the anchor, wherever the last press was.
                self.origin = (current.anchor, current.anchor);
                Selection {
                    head: at,
                    ..current
                }
            }
            (true, _) => {
                self.origin = (from, to);
                Selection {
                    anchor: from,
                    head: to,
                }
            }
            (false, _) if from < self.origin.0 => Selection {
                anchor: self.origin.1,
                head: from,
            },
            (false, _) => Selection {
                anchor: self.origin.0,
                head: to.max(self.origin.1),
            },
        }
    }
}

#[derive(Debug, PartialEq)]
enum CopyFailure {
    TooLarge,
    Error(String),
}

/// The selected text of `pages`, reading those not laid out with `read`; a line
/// break separates pages.
fn gather(
    pages: Vec<(usize, Range<usize>, Option<Arc<PageText>>)>,
    mut read: impl FnMut(usize) -> Result<Arc<PageText>, String>,
) -> Result<String, CopyFailure> {
    let mut text = String::new();
    for (page, range, laid_out) in pages {
        let laid_out = match laid_out {
            Some(laid_out) => laid_out,
            None => read(page).map_err(CopyFailure::Error)?,
        };
        let part = laid_out.slice(range);
        if !text.is_empty() && !text.ends_with('\n') && !part.is_empty() {
            text.push('\n');
        }
        text.push_str(part);
        if text.len() > MAX_COPY_BYTES {
            return Err(CopyFailure::TooLarge);
        }
    }
    Ok(text)
}

impl Pdf {
    /// The caret position under `pointer`, near page `index`, and whether the
    /// pointer is on a line of text.
    fn position_at(&self, index: usize, pointer: Point<Pixels>) -> (Position, bool) {
        let Some(bounds) = self.selection.frames.borrow().get(&index).copied() else {
            return ((index, 0), false);
        };
        let width = bounds.size.width.as_f32().max(1.0);
        let height = bounds.size.height.as_f32().max(1.0);
        let x = (pointer.x - bounds.origin.x).as_f32() / width;
        let y = (pointer.y - bounds.origin.y).as_f32() / height;
        match self.texts.get(&index) {
            Some(text) => (
                (index, text.position_at(x, y, width / height)),
                text.on_line(x, y),
            ),
            // Not laid out yet: the nearer of the page's start and end.
            None => ((index, if y < 0.5 { 0 } else { END }), false),
        }
    }

    /// The unit pressed at `position`: a caret, or the word or line around it.
    fn unit_at(&self, position: Position, granularity: usize) -> (Position, Position) {
        let (page, offset) = position;
        let range = match (granularity, self.texts.get(&page)) {
            (1, _) => offset..offset,
            (2, Some(text)) => text.word_at(offset),
            (_, Some(text)) => text.line_at(offset),
            (_, None) => 0..END,
        };
        ((page, range.start), (page, range.end))
    }

    pub(in crate::app::viewer) fn has_selection(&self) -> bool {
        self.selection
            .current
            .is_some_and(|selection| selection.anchor != selection.head)
    }

    /// The lines of page `index` once laid out, as fractions of the page.
    pub(super) fn lines(&self, index: usize) -> Vec<[f32; 4]> {
        self.texts
            .get(&index)
            .map_or_else(Vec::new, |text| text.line_bounds().collect())
    }

    /// Bands to draw over page `index`, as fractions of the page.
    pub(super) fn highlights(&self, index: usize) -> Vec<[f32; 4]> {
        let range = self
            .selection
            .current
            .and_then(|selection| selection.within(index));
        match (range, self.texts.get(&index)) {
            (Some(range), Some(text)) => text.highlights(range),
            _ => Vec::new(),
        }
    }
}

impl Viewer {
    /// A press (`start`) or a drag at `pointer`, near page `index`. `clicks` is 2
    /// for a word, 3 for the whole line.
    pub(in crate::app::viewer) fn pdf_pointer(
        &mut self,
        index: usize,
        pointer: Point<Pixels>,
        start: bool,
        extend: bool,
        clicks: usize,
        cx: &mut Context<Self>,
    ) {
        let Content::Pdf(pdf) = &mut self.content else {
            return;
        };
        if !pdf.selectable || (!start && !pdf.selection.dragging) {
            return;
        }
        let (at, on_line) = pdf.position_at(index, pointer);
        if start {
            pdf.selection.granularity = if extend { 1 } else { clicks.clamp(1, 3) };
        }
        // A double or triple press then drags by words or lines, as in readers;
        // away from the text, it places the caret only.
        let granularity = if on_line {
            pdf.selection.granularity
        } else {
            1
        };
        let unit = pdf.unit_at(at, granularity);
        let state = &mut pdf.selection;
        let selection = state.pointed(start, extend, at, unit);
        state.dragging |= start;
        if state.current != Some(selection) {
            state.current = Some(selection);
            cx.notify();
        }
    }

    pub(in crate::app::viewer) fn pdf_pointer_released(&mut self) {
        if let Content::Pdf(pdf) = &mut self.content {
            pdf.selection.dragging = false;
        }
    }

    /// Ctrl+A and Ctrl+C on a PDF whose text can be selected; `false` when not handled.
    pub(in crate::app::viewer) fn pdf_shortcut(
        &mut self,
        key: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Content::Pdf(pdf) = &mut self.content else {
            return false;
        };
        if !pdf.selectable {
            return false;
        }
        match key {
            "a" => {
                pdf.selection.current = Some(Selection {
                    anchor: (0, 0),
                    head: (pdf.sizes.len().saturating_sub(1), END),
                });
                cx.notify();
                true
            }
            "c" => {
                self.copy_pdf_selection(cx);
                true
            }
            _ => false,
        }
    }

    /// Copies at once when every selected page is laid out; otherwise the
    /// missing pages are read in the background first.
    fn copy_pdf_selection(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Content::Pdf(pdf) = &mut self.content else {
            return;
        };
        let Some(selection) = pdf.selection.current.filter(|_| pdf.has_selection()) else {
            return;
        };
        let (start, end) = selection.ordered();
        let last = end.0.min(pdf.sizes.len().saturating_sub(1));
        let pages: Vec<_> = (start.0..=last)
            .filter_map(|page| Some((page, selection.within(page)?, pdf.texts.get(&page).cloned())))
            .collect();
        if let Some(previous) = pdf.selection.copying.take() {
            previous.store(true, Ordering::Release);
        }
        if pages.iter().all(|(_, _, laid_out)| laid_out.is_some()) {
            let copied = gather(pages, |_| Err(SKIPPED.to_string()));
            self.finish_pdf_copy(copied, cx);
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        pdf.selection.copying = Some(cancelled.clone());
        let request = cancelled.clone();
        let session = pdf.session.clone();
        let completion = self.jobs.register(&pdf.path);
        let work = cx.background_executor().spawn(async move {
            // The lock is taken page by page, so shown pages keep rendering meanwhile.
            let copied = gather(pages, |page| {
                if cancelled.load(Ordering::Acquire) {
                    return Err(SKIPPED.to_string());
                }
                let mut session = session
                    .lock()
                    .map_err(|_| "PDF session unavailable".to_string())?;
                let text = session
                    .text(page as u32)
                    .map_err(|error| error.to_string())?;
                Ok(Arc::new(PageText::from(text)))
            });
            drop(session);
            drop(completion);
            copied
        });
        cx.spawn(async move |this, cx| {
            let copied = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Content::Pdf(pdf) = &mut this.content else {
                    return;
                };
                if !pdf
                    .selection
                    .copying
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &request))
                {
                    return;
                }
                pdf.selection.copying = None;
                this.finish_pdf_copy(copied, cx);
            });
        })
        .detach();
    }

    fn finish_pdf_copy(&mut self, copied: Result<String, CopyFailure>, cx: &mut Context<Self>) {
        match copied {
            Ok(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Err(CopyFailure::TooLarge) => self.copy_too_large(cx),
            Err(CopyFailure::Error(error)) if error == SKIPPED => {}
            Err(CopyFailure::Error(error)) => {
                let failed = super::super::image_copy::failure(error, cx);
                self.show_notice(failed, cx);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/selection.rs"]
mod tests;
