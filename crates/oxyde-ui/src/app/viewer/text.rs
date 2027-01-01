//! Whole text files, loaded in memory and wrapped at word boundaries for the
//! current width. In a monospace font every wrapped row has the same height, so
//! the row list (and the scrollbar) is exact from the first frame. Rows keep
//! byte ranges into the text and their logical line, which line numbers and
//! syntax highlighting can build on.
use super::{content::Content, Viewer};
use gpui::*;
use std::sync::Arc;
mod decode;
pub(super) use decode::decode;
mod selection;
pub(super) use selection::{word_at, MAX_COPY_BYTES};
mod syntax;

pub(super) fn code_highlights(
    language: &str,
    text: &str,
) -> Vec<(std::ops::Range<usize>, syntax::Kind)> {
    syntax::highlight_within(
        &format!("block.{language}"),
        text,
        Some(std::time::Duration::from_millis(200)),
    )
    .into_iter()
    .map(|span| (span.range, span.kind))
    .collect()
}

/// The face of a syntax category, in text files and rendered Markdown alike.
/// JetBrains Mono keeps its advance in bold and italic, so rows stay aligned.
pub(super) fn syntax_style(kind: syntax::Kind, theme: &crate::theme::OxydeTheme) -> HighlightStyle {
    use syntax::Kind;
    HighlightStyle {
        color: Some(match kind {
            Kind::Comment => theme.text_muted,
            Kind::String => theme.success_text,
            Kind::Constant | Kind::Bold => theme.warning_text,
            Kind::Keyword | Kind::Variable | Kind::Heading | Kind::Italic => theme.accent,
            Kind::Name => theme.file_icons.code,
            Kind::Invalid => theme.error,
        }),
        font_weight: (kind == Kind::Bold).then_some(FontWeight::BOLD),
        font_style: (kind == Kind::Italic).then_some(FontStyle::Italic),
        ..Default::default()
    }
}

/// Text kept in memory for display; a larger file shows its beginning. Below
/// 4 GiB, line and row offsets fit in `u32`, half the memory of `usize`.
pub(super) const MAX_TEXT_BYTES: u64 = 512 * 1024 * 1024;
type Offset = u32;
pub(super) const TEXT_SIZE: Rems = rems(0.8125);
pub(super) const ROW_HEIGHT: Rems = rems(1.25);
pub(super) const TEXT_PADDING: Rems = rems(1.0);
const TAB_COLUMNS: usize = 4;

pub(super) struct TextFile {
    text: Arc<String>,
    /// Byte offset where each logical line starts.
    lines: Arc<Vec<Offset>>,
    highlights: Arc<Vec<Arc<[syntax::Span]>>>,
    /// Path still to analyse, then the running analysis; the text is shown first.
    highlight_path: Option<String>,
    highlighting: Option<Task<()>>,
    /// Byte offset where each displayed row starts, for `columns`.
    rows: Arc<Vec<Offset>>,
    columns: usize,
    /// Width requested while a rewrap runs in the background.
    wrapping: Option<Task<()>>,
    pub(super) truncated: bool,
    pub(super) list: ListState,
    pub(super) row_height: Pixels,
    /// Width of one monospace column, measured with the wrap.
    pub(super) advance: Pixels,
    pub(super) selection: Option<selection::Selection>,
    pub(super) selecting: bool,
    /// 1 drags by characters, 2 by words, 3 by lines.
    granularity: usize,
    /// The unit pressed first, which a drag always keeps selected.
    origin: std::ops::Range<usize>,
}

/// Columns a character occupies in a monospace font (wide East Asian
/// characters and emoji take two).
fn columns_of(c: char) -> usize {
    match c {
        '\t' => TAB_COLUMNS,
        '\r' | '\n' => 0,
        '\u{1100}'..='\u{115F}'
        | '\u{2E80}'..='\u{A4CF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FF00}'..='\u{FF60}'
        | '\u{FFE0}'..='\u{FFE6}'
        | '\u{1F300}'..='\u{1FAFF}'
        | '\u{20000}'..='\u{3FFFD}' => 2,
        _ => 1,
    }
}

pub(super) fn line_starts(text: &str) -> Vec<Offset> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(index, _)| index + 1))
        .filter(|start| *start < text.len() || *start == 0)
        .map(|start| start as Offset)
        .collect()
}

/// Keep at least half the row for content in narrow panes or deeply indented files.
fn continuation_indent(line: &str, columns: usize) -> usize {
    let limit = columns / 2;
    let mut indent = 0;
    for c in line.chars().take_while(|c| matches!(c, ' ' | '\t')) {
        indent = (indent + columns_of(c)).min(limit);
        if indent == limit {
            break;
        }
    }
    indent
}

/// Greedy word wrap, preserving the logical line's indentation on continuations.
pub(super) fn wrap(text: &str, lines: &[Offset], columns: usize) -> Vec<Offset> {
    let columns = columns.max(1);
    let mut rows: Vec<Offset> = Vec::with_capacity(lines.len());
    for (index, &start) in lines.iter().enumerate() {
        let start = start as usize;
        let end = lines.get(index + 1).map_or(text.len(), |end| *end as usize);
        let indent = continuation_indent(&text[start..end], columns);
        let mut row_start = start;
        loop {
            rows.push(row_start as Offset);
            let available = columns - if row_start == start { 0 } else { indent };
            let mut used = 0;
            let mut breakable = None;
            let mut next = end;
            for (offset, c) in text[row_start..end].char_indices() {
                let at = row_start + offset;
                let width = columns_of(c);
                if width > 0 && used + width > available && used > 0 {
                    next = breakable.unwrap_or(at);
                    break;
                }
                used += width;
                if c == ' ' || c == '\t' {
                    breakable = Some(at + c.len_utf8());
                }
            }
            if next == end {
                break;
            }
            row_start = next;
        }
    }
    if rows.is_empty() {
        rows.push(0);
    }
    rows
}

/// Read in parts, so that a file left meanwhile does not hold the Viewer's queue to its
/// end.
fn read(path: &str, cancelled: &dyn Fn() -> bool) -> std::io::Result<(String, bool)> {
    use std::io::Read;
    let file = oxyde_core::utils::open_regular::open_regular(std::path::Path::new(path))?;
    let length = file.metadata()?.len();
    let mut bytes = Vec::new();
    // Sized once: growing a large buffer copies it.
    bytes
        .try_reserve(length.min(MAX_TEXT_BYTES) as usize)
        .map_err(|_| std::io::ErrorKind::OutOfMemory)?;
    let mut reader = file.take(MAX_TEXT_BYTES);
    loop {
        if cancelled() {
            return Err(std::io::Error::other("Viewer text no longer shown"));
        }
        if reader.by_ref().take(1024 * 1024).read_to_end(&mut bytes)? == 0 {
            break;
        }
    }
    Ok((decode(bytes), length > MAX_TEXT_BYTES))
}

/// Shared, immutable view of the wrapped rows for the list's item renderer.
#[derive(Clone)]
pub(super) struct Rows {
    text: Arc<String>,
    rows: Arc<Vec<Offset>>,
    lines: Arc<Vec<Offset>>,
    /// The analysis's chunks, in order and never empty: a new one is added without
    /// copying the others, which the rows being drawn still hold.
    highlights: Arc<Vec<Arc<[syntax::Span]>>>,
    columns: usize,
}

impl TextFile {
    pub(super) fn has_highlighting(&self) -> bool {
        !self.highlights.is_empty()
    }

    pub(super) fn rows(&self) -> Rows {
        Rows {
            text: self.text.clone(),
            rows: self.rows.clone(),
            lines: self.lines.clone(),
            highlights: self.highlights.clone(),
            columns: self.columns,
        }
    }

    pub(super) fn gutter_width(&self) -> Rems {
        rems((self.lines.len().max(1).ilog10() + 1) as f32 * 0.8125 * 0.6 + 1.0)
    }
}

impl Rows {
    fn indent(&self, index: usize) -> usize {
        let Some(&start) = self.rows.get(index) else {
            return 0;
        };
        let line = self
            .lines
            .partition_point(|line| *line <= start)
            .saturating_sub(1);
        let origin = self.lines[line];
        if origin == start {
            return 0;
        }
        continuation_indent(&self.text[origin as usize..], self.columns)
    }

    pub(super) fn line_number(&self, index: usize) -> String {
        self.rows
            .get(index)
            .and_then(|start| self.lines.binary_search(start).ok())
            .map(|line| (line + 1).to_string())
            .unwrap_or_default()
    }

    pub(super) fn styled_row(&self, index: usize, theme: &crate::theme::OxydeTheme) -> StyledText {
        let value = self.row(index).unwrap_or_default();
        StyledText::new(value).with_highlights(self.row_highlights(index, theme))
    }

    fn row_highlights(
        &self,
        index: usize,
        theme: &crate::theme::OxydeTheme,
    ) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
        let Some(&start) = self.rows.get(index) else {
            return Vec::new();
        };
        let start = start as usize;
        let end = self
            .rows
            .get(index + 1)
            .map_or(self.text.len(), |end| *end as usize);
        let source = self.text[start..end].trim_end_matches(['\n', '\r']);
        let end = start + source.len();
        let chunk = self
            .highlights
            .partition_point(|chunk| chunk.last().is_none_or(|span| span.range.end <= start));
        let first = self.highlights.get(chunk).map_or(0, |spans| {
            spans.partition_point(|span| span.range.end <= start)
        });
        let indent = self.indent(index);
        let spans = self
            .highlights
            .iter()
            .skip(chunk)
            .enumerate()
            .flat_map(|(offset, spans)| spans[if offset == 0 { first } else { 0 }..].iter());
        spans
            .take_while(|span| span.range.start < end)
            .map(|span| {
                let range = span.range.start.max(start) - start..span.range.end.min(end) - start;
                let expanded = |offset| {
                    indent
                        + offset
                        + source[..offset]
                            .bytes()
                            .filter(|byte| *byte == b'\t')
                            .count()
                            * (TAB_COLUMNS - 1)
                };
                (
                    expanded(range.start)..expanded(range.end),
                    syntax_style(span.kind, theme),
                )
            })
            .collect()
    }

    /// Displayed row, without its line ending; tabs become spaces.
    pub(super) fn row(&self, index: usize) -> Option<SharedString> {
        let start = *self.rows.get(index)? as usize;
        let end = self
            .rows
            .get(index + 1)
            .map_or(self.text.len(), |end| *end as usize);
        let row = self.text[start..end].trim_end_matches(['\n', '\r']);
        Some(SharedString::from(format!(
            "{}{}",
            " ".repeat(self.indent(index)),
            row.replace('\t', &" ".repeat(TAB_COLUMNS))
        )))
    }
}

impl Viewer {
    pub(super) fn load_text(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        let wanted = self.wanted.clone();
        let work = self.load_work(move || {
            let left = || wanted.load(std::sync::atomic::Ordering::Acquire) != generation;
            let (text, truncated) = read(&path, &left)?;
            let lines = line_starts(&text);
            Ok::<_, std::io::Error>((text, lines, path, truncated))
        });
        self.finish(
            generation,
            work,
            |(text, lines, path, truncated)| {
                // Until the first wrap, rows are the logical lines themselves;
                // the text moves into its Arc (an `Arc<str>` would copy it).
                let lines = Arc::new(lines);
                Content::Text(TextFile {
                    text: Arc::new(text),
                    list: ListState::new(lines.len(), ListAlignment::Top, px(800.0)),
                    rows: lines.clone(),
                    lines,
                    highlights: Arc::new(Vec::new()),
                    highlight_path: Some(path),
                    highlighting: None,
                    columns: 0,
                    wrapping: None,
                    truncated,
                    row_height: px(0.0),
                    advance: px(0.0),
                    selection: None,
                    selecting: false,
                    granularity: 1,
                    origin: 0..0,
                })
            },
            cx,
        );
    }

    /// Rewraps in the background when the available columns change, keeping
    /// the first visible row's text in view.
    pub(super) fn sync_text_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_highlighting(cx);
        let Content::Text(text) = &mut self.content else {
            return;
        };
        let rem = window.rem_size();
        let height = ROW_HEIGHT.to_pixels(rem);
        if text.row_height != height {
            let top = text.list.logical_scroll_top();
            text.list.reset_with_uniform_height(text.rows.len(), height);
            text.list.scroll_to(top);
            text.row_height = height;
        }
        let width = text.list.viewport_bounds().size.width;
        if width <= px(0.0) {
            return;
        }
        let font = window.text_style().font();
        let font = Font {
            family: "JetBrains Mono".into(),
            ..font
        };
        let system = window.text_system();
        let advance = system
            .advance(system.resolve_font(&font), TEXT_SIZE.to_pixels(rem), 'm')
            .map(|size| size.width)
            .unwrap_or(TEXT_SIZE.to_pixels(rem) * 0.6);
        text.advance = advance;
        let usable = width - TEXT_PADDING.to_pixels(rem) * 2.0 - text.gutter_width().to_pixels(rem);
        let columns = ((usable / advance).floor() as usize).max(1);
        // One rewrap at a time: one started is not stopped by dropping it, and the next
        // starts for the width of the frame that follows this one's end.
        if text.columns == columns || text.wrapping.is_some() {
            return;
        }
        let (source, lines) = (text.text.clone(), text.lines.clone());
        let generation = self.generation;
        let work = cx
            .background_executor()
            .spawn(async move { wrap(&source, &lines, columns) });
        let task = cx.spawn(async move |this, cx| {
            let rows = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Content::Text(text) = &mut this.content else {
                    return;
                };
                // Keep the text at the top of the view, whatever its new row.
                let top = text.list.logical_scroll_top().item_ix;
                let anchor = text.rows.get(top).copied().unwrap_or(0);
                // Free the old rows before publishing the new ones.
                text.rows = Arc::new(Vec::new());
                let row = rows
                    .partition_point(|start| *start <= anchor)
                    .saturating_sub(1);
                text.rows = Arc::new(rows);
                text.columns = columns;
                text.wrapping = None;
                text.list
                    .reset_with_uniform_height(text.rows.len(), text.row_height);
                text.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.0),
                });
                cx.notify();
            });
        });
        text.wrapping = Some(task);
    }
}

impl Viewer {
    /// Starts the syntax analysis once the text is displayed and publishes it
    /// chunk by chunk; dropping the content (another file) stops it.
    fn sync_highlighting(&mut self, cx: &mut Context<Self>) {
        use futures::StreamExt;
        let Content::Text(text) = &mut self.content else {
            return;
        };
        let Some(path) = text.highlight_path.take() else {
            return;
        };
        let source = text.text.clone();
        let generation = self.generation;
        let (sender, mut chunks) = futures::channel::mpsc::unbounded();
        let work = cx.background_executor().spawn(async move {
            syntax::highlight_progressively(&path, &source, |chunk| {
                sender.unbounded_send(chunk).is_ok()
            });
        });
        text.highlighting = Some(cx.spawn(async move |this, cx| {
            let _work = work;
            while let Some(chunk) = chunks.next().await {
                let current = this.update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    let Content::Text(text) = &mut this.content else {
                        return false;
                    };
                    if !chunk.is_empty() {
                        Arc::make_mut(&mut text.highlights).push(chunk.into());
                        cx.notify();
                    }
                    true
                });
                if !matches!(current, Ok(true)) {
                    return;
                }
            }
        }));
    }
}

#[cfg(test)]
#[path = "tests/text.rs"]
mod tests;
