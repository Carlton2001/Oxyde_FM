//! Markdown parsing is bounded and performed off the UI thread. Images use
//! the existing isolated preview decoder and its shared memory budget. The
//! rendering follows MDen's reader in a centered column of flat blocks.
mod autolink;
mod frame;
mod html;
mod inline;
mod links;
mod loading;
mod panels;
mod parse;
mod sections;
mod selection;
use super::{content::Content, Viewer};
use crate::{
    components::tooltip::NativeTooltipExt,
    i18n::{I18nContext, Message},
    theme::ThemeContext,
};
use gpui::{prelude::*, *};
use inline::Inline;
use parse::{Block, Kind};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

pub(super) struct Markdown {
    blocks: Rc<RefCell<Vec<Block>>>,
    pub(super) list: ListState,
    /// Images by block, with the file each one shows.
    images: HashMap<usize, (String, ImageState)>,
    truncated: bool,
    selection: Option<selection::Selection>,
    pub(super) selecting: bool,
    /// 1 drags by characters, 2 by words, 3 by blocks.
    granularity: usize,
    /// The code block just copied, shown with a check until the task clears it.
    copied: Option<(usize, Task<()>)>,
    /// The table under the pointer, by its header row, which shows its copy button,
    /// and the row the pointer is on.
    hovered_table: Option<(usize, usize)>,
    /// Set when the hovered table's row is painted, checked once the list is.
    hover_painted: Rc<Cell<bool>>,
    /// The unit pressed first, which a drag always keeps selected.
    origin: (selection::Position, selection::Position),
    /// `<details>` sections, by number.
    sections: sections::Sections,
    /// Whether the front matter is unfolded.
    metadata_open: bool,
}

/// Decoded images a document keeps at once.
const MAX_MARKDOWN_IMAGES: usize = 32;

enum ImageState {
    Pending { _task: Task<()> },
    Ready(Arc<RenderImage>),
    Failed,
}

impl Markdown {
    pub(super) fn block_count(&self) -> usize {
        self.blocks.borrow().len()
    }

    pub(super) fn block_len(&self, index: usize) -> usize {
        self.blocks
            .borrow()
            .get(index)
            .map_or(0, |block| block.text.len())
    }

    pub(super) fn images(&self) -> Vec<Arc<RenderImage>> {
        self.images
            .values()
            .filter_map(|(_, state)| match state {
                ImageState::Ready(image) => Some(image.clone()),
                _ => None,
            })
            .collect()
    }
}

/// The hovered table once row `row` of `table` is entered or left. Rows touch, and the
/// row entered may hear it before the row left: only the row recorded clears it.
fn table_hover(
    current: Option<(usize, usize)>,
    table: usize,
    row: usize,
    hovered: bool,
) -> Option<(usize, usize)> {
    if hovered {
        Some((table, row))
    } else {
        current.filter(|current| *current != (table, row))
    }
}

pub(super) fn is_markdown(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["md", "markdown", "mdown", "mkd", "mkdn"]
                .iter()
                .any(|name| ext.eq_ignore_ascii_case(name))
        })
}

impl Viewer {
    /// The copy button shows a check for a moment.
    fn show_code_copied(&mut self, index: usize, cx: &mut Context<Self>) {
        let Content::Markdown(document) = &mut self.content else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Content::Markdown(document) = &mut this.content {
                    if document
                        .copied
                        .as_ref()
                        .is_some_and(|(copied, _)| *copied == index)
                    {
                        document.copied = None;
                        cx.notify();
                    }
                }
            });
        });
        document.copied = Some((index, task));
        cx.notify();
    }

    fn request_markdown_image(&mut self, index: usize, path: String, cx: &mut Context<Self>) {
        // An image being deleted stays closed; a deletion waits for one being read.
        if self.deletion_blocks(&path) {
            return;
        }
        let Content::Markdown(document) = &mut self.content else {
            return;
        };
        match document.images.get(&index) {
            Some((shown, _)) if *shown == path => return,
            // A `<picture>` changes variant with the theme.
            Some(_) => {
                if let Some((_, ImageState::Ready(image))) = document.images.remove(&index) {
                    super::content::retire_images(vec![image], cx);
                }
            }
            None => {}
        }
        if document.images.len() >= MAX_MARKDOWN_IMAGES {
            // Only painted rows ask: the image farthest from this one has scrolled away
            // and is asked again if it comes back.
            let Some(farthest) = document
                .images
                .iter()
                .filter(|(_, (_, state))| !matches!(state, ImageState::Pending { .. }))
                .map(|(shown, _)| *shown)
                .max_by_key(|shown| shown.abs_diff(index))
            else {
                return;
            };
            if let Some((_, ImageState::Ready(image))) = document.images.remove(&farthest) {
                super::content::retire_images(vec![image], cx);
            }
            document.list.remeasure_items(farthest..farthest + 1);
        }
        let reading = self.jobs.register(&path);
        let renderer = cx.svg_renderer();
        let generation = self.generation;
        let wanted = self.wanted.clone();
        let source = path.clone();
        let work = crate::preview_jobs::load(move || {
            let _reading = reading;
            if wanted.load(std::sync::atomic::Ordering::Acquire) != generation {
                return Err("Markdown image no longer shown".to_string());
            }
            crate::image_preview::load_path(std::path::Path::new(&source), &renderer)
                .map(|preview| {
                    crate::memory_diagnostics::track(
                        &preview.image,
                        crate::memory_diagnostics::State::Decoded,
                    );
                    preview.image
                })
                .map_err(|error| error.to_string())
        });
        let shown = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Content::Markdown(document) = &mut this.content else {
                    return;
                };
                if document
                    .images
                    .get(&index)
                    .is_none_or(|(path, _)| *path != shown)
                {
                    return;
                }
                let state = match result {
                    Ok(image) => {
                        crate::memory_diagnostics::track(
                            &image,
                            crate::memory_diagnostics::State::Shown,
                        );
                        ImageState::Ready(image)
                    }
                    Err(error) => {
                        log::debug!("Markdown image unavailable: {error}");
                        ImageState::Failed
                    }
                };
                document.images.insert(index, (shown, state));
                // Re-measure only this block, preserving the logical scroll anchor.
                document.list.remeasure_items(index..index + 1);
                cx.notify();
            });
        });
        document
            .images
            .insert(index, (path, ImageState::Pending { _task: task }));
    }

    pub(super) fn render_markdown(&self, cx: &mut Context<Self>) -> AnyElement {
        let Content::Markdown(document) = &self.content else {
            return div().into_any_element();
        };
        let blocks = document.blocks.clone();
        let blocks_for_copy = document.blocks.clone();
        let handle = cx.entity().downgrade();
        let selection = document.selection;
        let copied = document.copied.as_ref().map(|(index, _)| *index);
        let hovered_table = document.hovered_table.map(|(table, _)| table);
        let hovered_row = document.hovered_table.map(|(_, row)| row);
        let hover_painted = document.hover_painted.clone();
        let hover_check = hovered_row
            .map(|row| stale_hover_check(cx.entity().downgrade(), row, hover_painted.clone()));
        let sections = document.sections.clone();
        let metadata_open = document.metadata_open;
        let body = list(document.list.clone(), move |index, _, cx| {
            let blocks = blocks.borrow();
            let Some(block) = blocks.get(index) else {
                return div().into_any_element();
            };
            if sections::hidden(&sections, block) {
                return div().into_any_element();
            }
            let theme = *cx.theme();
            let visible = |from: Option<usize>, step: isize| {
                let mut at = from?;
                loop {
                    let candidate = blocks.get(at)?;
                    if !sections::hidden(&sections, candidate) {
                        return Some(candidate);
                    }
                    at = at.checked_add_signed(step)?;
                }
            };
            let previous = visible(index.checked_sub(1), -1);
            let next = visible(Some(index + 1), 1);
            let selected =
                selection.and_then(|selection| selection.within(index, block.text.len()));
            let content = match &block.kind {
                Kind::TableRow(header, alignments) => {
                    let header = *header;
                    // The table starts at the nearest header at or above this row.
                    let table = (0..=index)
                        .rev()
                        .find(|row| matches!(blocks[*row].kind, Kind::TableRow(true, _)))
                        .unwrap_or(index);
                    let place = panels::RowPlace {
                        header,
                        last: !matches!(
                            next.map(|next| &next.kind),
                            Some(Kind::TableRow(false, _))
                        ),
                        number: index - table,
                    };
                    let button = header.then(|| {
                        // Assembled on the press, not at each render: a table may be long.
                        let rows = blocks_for_copy.clone();
                        let source = move || {
                            // Tab-separated rows paste as a table in spreadsheets.
                            rows.borrow()[index..]
                                .iter()
                                .enumerate()
                                .take_while(|(offset, row)| {
                                    matches!(row.kind, Kind::TableRow(false, _)) || *offset == 0
                                })
                                .map(|(_, row)| row.text.strip_suffix('\t').unwrap_or(&row.text))
                                .collect::<Vec<_>>()
                                .join("\n")
                        };
                        let done = copied == Some(index);
                        panels::copy_button(index, source, done, &handle, cx)
                            .absolute()
                            .top(rems(0.25))
                            .right(rems(0.25))
                            .bg(theme.surface)
                            .when(!done && hovered_table != Some(index), |button| {
                                button.opacity(0.0)
                            })
                    });
                    let hover = handle.clone();
                    let painted = (hovered_row == Some(index)).then(|| {
                        let painted = hover_painted.clone();
                        canvas(|_, _, _| (), move |_, _, _, _| painted.set(true))
                            .absolute()
                            .size_0()
                    });
                    div()
                        .id(("viewer-markdown-table-row", index))
                        .relative()
                        .on_hover(move |hovered, _, cx| {
                            let _ = hover.update(cx, |this, cx| {
                                let Content::Markdown(document) = &mut this.content else {
                                    return;
                                };
                                let next =
                                    table_hover(document.hovered_table, table, index, *hovered);
                                if document.hovered_table != next {
                                    document.hovered_table = next;
                                    cx.notify();
                                }
                            });
                        })
                        .child(panels::table_row(block, alignments, place, &handle, &theme))
                        .children(painted)
                        // Painted after the next rows, which it may overlap slightly.
                        .children(button.map(|button| deferred(button).with_priority(1)))
                        .into_any_element()
                }
                Kind::Image(picture) => {
                    let dark = !crate::theme::is_light_background(theme.background);
                    let path = picture
                        .dark
                        .clone()
                        .filter(|_| dark)
                        .or_else(|| picture.path.clone());
                    let loaded = handle
                        .update(cx, |this, _| match &this.content {
                            Content::Markdown(document) => match document.images.get(&index) {
                                Some((shown, ImageState::Ready(image)))
                                    if Some(shown) == path.as_ref() =>
                                {
                                    Some(image.clone())
                                }
                                _ => None,
                            },
                            _ => None,
                        })
                        .ok()
                        .flatten();
                    let link = block
                        .links
                        .first()
                        .map(|(_, destination)| destination.clone());
                    let shown = loaded.is_some();
                    let element = panels::image(picture, loaded)
                        .relative()
                        .when_some(path, |frame, path| {
                            let handle = handle.clone();
                            frame.child(
                                canvas(
                                    |_, _, _| (),
                                    move |_, _, _, cx| {
                                        // Measuring the document must not decode offscreen
                                        // images. Only painted list rows request their image.
                                        let _ = handle.update(cx, |this, cx| {
                                            this.request_markdown_image(index, path.clone(), cx);
                                        });
                                    },
                                )
                                .absolute()
                                .size_0(),
                            )
                        })
                        .when(!shown, |frame| {
                            frame
                                .text_color(theme.text_muted)
                                .child(if block.text.is_empty() {
                                    cx.i18n().text(Message::PreviewUnavailable)
                                } else {
                                    block.text.clone().into()
                                })
                        });
                    match link {
                        // An image inside a link follows it, as a badge does.
                        Some(destination) => {
                            let follow = handle.clone();
                            div()
                                .id(("viewer-markdown-image-link", index))
                                .cursor(CursorStyle::PointingHand)
                                .fixed_tooltip(crate::components::tooltip::Tooltip::text(
                                    SharedString::from(destination.to_string()),
                                ))
                                .on_click(move |_, _, cx| {
                                    let _ = follow.update(cx, |viewer, cx| {
                                        viewer.follow_markdown_link(&destination, cx)
                                    });
                                })
                                .child(element)
                                .into_any_element()
                        }
                        None => element.into_any_element(),
                    }
                }
                Kind::Rule => div()
                    .w_full()
                    .h(rems(0.0625))
                    .my(rems(0.375))
                    .bg(theme.border)
                    .into_any_element(),
                Kind::AlertTitle(alert) => {
                    panels::alert_title(*alert, &theme, cx).into_any_element()
                }
                Kind::Summary(section) => {
                    let id = section.id;
                    let open = sections.get(id as usize).is_some_and(|(_, open)| *open);
                    let label = if block.text.is_empty() {
                        cx.i18n().text(Message::MarkdownDetails)
                    } else {
                        block.text.clone().into()
                    };
                    let toggle = handle.clone();
                    panels::fold_header(("viewer-markdown-summary", index), label, open, &theme)
                        .on_click(move |_, _, cx| {
                            let _ = toggle
                                .update(cx, |viewer, cx| viewer.toggle_markdown_section(id, cx));
                        })
                        .into_any_element()
                }
                Kind::Metadata => {
                    let toggle = handle.clone();
                    let header = panels::fold_header(
                        ("viewer-markdown-metadata", index),
                        cx.i18n().text(Message::MarkdownMetadata),
                        metadata_open,
                        &theme,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = toggle
                            .update(cx, |viewer, cx| viewer.toggle_markdown_metadata(index, cx));
                    });
                    panels::metadata(header, metadata_open.then_some(block.text.as_str()), &theme)
                        .into_any_element()
                }
                Kind::Code(language) => {
                    let (layout, text) =
                        Inline::new(&block.text, 0, &block.spans, &block.links, selected, &theme)
                            .build(("viewer-markdown-code-text", index), &handle);
                    let code = blocks_for_copy.clone();
                    let source = move || {
                        code.borrow()
                            .get(index)
                            .map(|block| block.text.clone())
                            .unwrap_or_default()
                    };
                    let done = copied == Some(index);
                    let copy =
                        panels::copy_button(index, source, done, &handle, cx).into_any_element();
                    panels::selectable(
                        div().id(("viewer-markdown-block", index)),
                        index,
                        layout,
                        &handle,
                    )
                    .child(panels::code(
                        index,
                        language.as_deref(),
                        text,
                        copy,
                        &theme,
                        cx,
                    ))
                    .into_any_element()
                }
                Kind::Paragraph | Kind::Heading(_) => {
                    let (layout, text) =
                        Inline::new(&block.text, 0, &block.spans, &block.links, selected, &theme)
                            .build(("viewer-markdown-text", index), &handle);
                    let frame = panels::selectable(
                        div().id(("viewer-markdown-block", index)),
                        index,
                        layout,
                        &handle,
                    );
                    match block.kind {
                        Kind::Heading(level) => heading(frame, level),
                        _ => frame,
                    }
                    .child(text)
                    .into_any_element()
                }
            };
            let content = div()
                .text_size(frame::TEXT_SIZE)
                .line_height(frame::LINE_HEIGHT)
                .text_color(theme.text)
                .child(content)
                .into_any_element();
            frame::row(block, previous, next, content, &theme)
        })
        .size_full()
        .py(rems(1.0));
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(document.truncated, |frame| {
                frame.child(
                    div().w_full().flex().justify_center().child(
                        div()
                            .w_full()
                            .max_w(frame::COLUMN_WIDTH)
                            .px(rems(1.5))
                            .text_color(cx.theme().text_muted)
                            .child(cx.i18n().text(Message::ViewerTextTruncated)),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.markdown_pointer_released()),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.markdown_pointer_released()),
                    )
                    .child(self.selection_drag_listener(cx))
                    .child(body)
                    .children(hover_check),
            )
            .into_any_element()
    }
}

/// After each frame with a hovered table: a row scrolled out of the list is no
/// longer painted and never hears the pointer leave, so its hover is dropped.
fn stale_hover_check(
    viewer: WeakEntity<Viewer>,
    row: usize,
    painted: Rc<Cell<bool>>,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            // Painted after the list: its rows have run.
            if painted.replace(false) {
                return;
            }
            let viewer = viewer.clone();
            window.defer(cx, move |_, cx| {
                let _ = viewer.update(cx, |this, cx| {
                    let Content::Markdown(document) = &mut this.content else {
                        return;
                    };
                    if document
                        .hovered_table
                        .is_some_and(|(_, hovered)| hovered == row)
                    {
                        document.hovered_table = None;
                        cx.notify();
                    }
                });
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// MDen's heading scale, over the body text: semibold, H6 in italics.
fn heading(frame: Stateful<Div>, level: u8) -> Stateful<Div> {
    let size = frame::BODY
        * match level {
            1 => 2.125,
            2 => 1.6875,
            3 => 1.375,
            4 => 1.1875,
            5 => 1.0625,
            _ => 1.0,
        };
    frame
        .pt(rems(0.375))
        .text_size(rems(size))
        .line_height(rems(size * 1.25))
        .font_weight(FontWeight::SEMIBOLD)
        .when(level >= 6, |heading| heading.italic())
}

#[cfg(test)]
#[path = "markdown/tests/hover.rs"]
mod hover_tests;
