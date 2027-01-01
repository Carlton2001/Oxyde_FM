use super::links::{footnote_anchor, slug};
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};
use std::{collections::HashMap, ops::Range, path::Path, sync::Arc};
mod html_events;

/// Code a document colors, counted in bytes so the same file always shows the same.
const MAX_HIGHLIGHTED_BYTES: usize = 1024 * 1024;

#[derive(Clone)]
pub(super) enum Kind {
    Paragraph,
    Heading(u8),
    /// A code block and its language, as its label shows it.
    Code(Option<Arc<str>>),
    /// The title line of a GitHub alert, written by the view in its language.
    AlertTitle(BlockQuoteKind),
    Rule,
    /// A table row, whether it is the header, and its columns' alignment.
    TableRow(bool, Arc<[Alignment]>),
    Image(Image),
    /// The `<summary>` line of a `<details>` section, which folds what follows.
    Summary(Section),
    /// The YAML or TOML front matter, folded under a title.
    Metadata,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Section {
    /// Sections are numbered from zero in document order.
    pub(super) id: u32,
    pub(super) parent: Option<u32>,
    /// `<details open>`.
    pub(super) open: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Image {
    /// A file beside the document; remote images show their alt text.
    pub(super) path: Option<String>,
    /// The `<picture>` variant for dark themes.
    pub(super) dark: Option<String>,
    pub(super) width: Option<Width>,
    pub(super) align: Align,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Width {
    Pixels(f32),
    Percent(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// What encloses a block, outermost first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Container {
    /// A list item: its marker column, wider for numbers.
    Item { ordered: bool },
    /// A block quote, or a GitHub alert of the given kind; nested quotes keep
    /// the alert around them. `id` tells consecutive quotes apart.
    Quote {
        id: u32,
        alert: Option<BlockQuoteKind>,
    },
}

/// What a list item's first block shows in its marker column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Marker {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Script {
    Sub,
    Super,
}

#[derive(Clone, Default)]
pub(super) struct Span {
    pub(super) range: Range<usize>,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) code: bool,
    pub(super) strike: bool,
    pub(super) underline: bool,
    pub(super) mark: bool,
    pub(super) link: bool,
    pub(super) script: Option<Script>,
    pub(super) syntax: Option<mden_syntax::Kind>,
}

pub(super) struct Block {
    pub(super) kind: Kind,
    pub(super) text: String,
    pub(super) spans: Vec<Span>,
    pub(super) containers: Arc<[Container]>,
    pub(super) marker: Option<Marker>,
    /// Link destinations, by text range, in order.
    pub(super) links: Vec<(Range<usize>, Arc<str>)>,
    /// Anchors that lead here: heading slugs, `<a name>` and footnotes.
    pub(super) anchors: Vec<String>,
    /// The innermost `<details>` section around the block.
    pub(super) section: Option<u32>,
    /// Goes on the line where the previous block of text ends: a long block split
    /// for display, or a heading or table row an image interrupts. Copies join them.
    pub(super) continued: bool,
    /// For a table row, how many blocks after its header row's it comes.
    pub(super) table_row: usize,
    /// Where `TAB` stands for a tab of a code block, in order.
    pub(super) tabs: Vec<usize>,
}

/// How a tab shows.
const TAB: &str = "    ";

impl Block {
    /// What `range` of the text copies: a code block gets its tabs back.
    pub(super) fn source(&self, range: Range<usize>) -> String {
        let mut source = String::with_capacity(range.len());
        let mut from = range.start;
        let whole = |tab: &usize| range.start <= *tab && tab + TAB.len() <= range.end;
        for tab in self.tabs.iter().copied().filter(whole) {
            source.push_str(&self.text[from..tab]);
            source.push('\t');
            from = tab + TAB.len();
        }
        source.push_str(&self.text[from..range.end]);
        source
    }
}

pub(super) fn local_image(base: &str, destination: &str) -> Option<String> {
    let destination = destination.split(['?', '#']).next()?;
    let decoded = percent_encoding::percent_decode_str(destination)
        .decode_utf8()
        .ok()?;
    let path = Path::new(decoded.as_ref());
    // Relative file references only: never treat URLs or UNC paths as images.
    if decoded.is_empty()
        || decoded.contains(':')
        || path.has_root()
        || decoded.starts_with(['/', '\\'])
    {
        return None;
    }
    // Inside the document's folder, and never a device Windows would open instead.
    let unsafe_part = |part: &std::ffi::OsStr| {
        part.to_str().is_none_or(|part| {
            cfg!(windows)
                && oxyde_platform_api::utils::archive_security::reserved_windows_name(part)
        })
    };
    if path.components().any(|component| match component {
        std::path::Component::Normal(part) => unsafe_part(part),
        std::path::Component::CurDir => false,
        _ => true,
    }) {
        return None;
    }
    let full = Path::new(base).parent()?.join(path);
    Some(full.to_string_lossy().into_owned())
}

/// Inline styles when a paragraph, heading, table cell or list item starts.
#[derive(Clone, Copy)]
struct Marks {
    bold: usize,
    italic: usize,
    strike: usize,
    underline: usize,
    mark: usize,
    code: usize,
    scripts: usize,
    links: usize,
    anchors: usize,
}

struct Builder<'a> {
    publish: &'a mut dyn FnMut(Vec<Block>) -> bool,
    cancelled: &'a dyn Fn() -> bool,
    /// The document, against which images resolve.
    path: &'a str,
    stopped: bool,
    first: bool,
    blocks: Vec<Block>,
    kind: Kind,
    text: String,
    spans: Vec<Span>,
    bold: usize,
    italic: usize,
    strike: usize,
    underline: usize,
    mark: usize,
    scripts: Vec<Script>,
    /// Destinations of the open links, innermost last.
    link_stack: Vec<Arc<str>>,
    links: Vec<(Range<usize>, Arc<str>)>,
    /// Open inline HTML code elements (`<code>`, `<kbd>`…).
    code: usize,
    /// Inside an HTML `<pre>` element.
    html_pre: bool,
    /// The raw HTML block being read, interpreted once whole.
    html: Option<String>,
    /// Whether each open `<a>` opened a link.
    html_anchors: Vec<bool>,
    /// Inline styles at the start of each open Markdown block, outermost first.
    marks: Vec<Marks>,
    /// Inside a comment that inline HTML left open.
    comment: bool,
    /// The alignment of the open HTML `<p>` or `<div>`.
    align: Align,
    /// A `<picture>`'s dark variant, for the `<img>` that ends it.
    picture_dark: Option<String>,
    /// A `<details>` waiting for its `<summary>`, and whether it starts open.
    details: Option<bool>,
    /// The `<summary>` text being read.
    summary: Option<String>,
    sections: Vec<u32>,
    next_section: u32,
    lists: Vec<Option<u64>>,
    containers: Vec<Container>,
    /// `containers`, shared by the blocks until it changes.
    shared_containers: Arc<[Container]>,
    next_quote: u32,
    /// The marker of the item whose first block is still to come.
    marker: Option<Marker>,
    /// Anchors for the next block.
    anchors: Vec<String>,
    /// How many headings took each slug, for GitHub's `-1`, `-2` suffixes.
    slugs: HashMap<String, usize>,
    alignments: Arc<[Alignment]>,
    /// Consecutive text, joined so autolinks are found across parser splits.
    pending: String,
    /// As in `Block`, for the text of the block under way.
    tabs: Vec<usize>,
    /// Footnote numbers, in order of first reference like GitHub.
    footnotes: HashMap<String, usize>,
    /// The number of the footnote definition being read; its blocks go last.
    footnote: Option<usize>,
    notes: Vec<(usize, Block)>,
    /// Code bytes colored so far, against `MAX_HIGHLIGHTED_BYTES`.
    highlighted: usize,
    /// The next block is `continued`.
    continued: bool,
    /// Blocks since the last table header row.
    since_header: usize,
}

impl Builder<'_> {
    fn flush(&mut self) {
        if self.stopped || (self.cancelled)() {
            return;
        }
        if self.text.is_empty()
            && self.marker.is_none()
            && !matches!(
                self.kind,
                Kind::Image(_) | Kind::Rule | Kind::AlertTitle(_) | Kind::Summary(_)
            )
        {
            // A heading or code block ends: the next block starts plain.
            self.kind = Kind::Paragraph;
            self.continued = false;
            return;
        }
        let text = std::mem::take(&mut self.text);
        let mut spans = std::mem::take(&mut self.spans);
        if let Kind::Code(language) = &self.kind {
            if self.highlighted + text.len() <= MAX_HIGHLIGHTED_BYTES {
                self.highlighted += text.len();
                spans =
                    super::super::text::code_highlights(language.as_deref().unwrap_or(""), &text)
                        .into_iter()
                        .map(|(range, syntax)| Span {
                            range,
                            syntax: Some(syntax),
                            ..Default::default()
                        })
                        .collect();
            }
        }
        self.since_header = match self.kind {
            Kind::TableRow(true, _) => 0,
            _ => self.since_header + 1,
        };
        let block = Block {
            table_row: self.since_header,
            kind: std::mem::replace(&mut self.kind, Kind::Paragraph),
            text,
            spans,
            containers: self.shared_containers.clone(),
            marker: self.marker.take(),
            links: std::mem::take(&mut self.links),
            anchors: std::mem::take(&mut self.anchors),
            section: self.sections.last().copied(),
            continued: std::mem::take(&mut self.continued),
            tabs: std::mem::take(&mut self.tabs),
        };
        if let Some(number) = self.footnote {
            self.notes.push((number, block));
            return;
        }
        self.blocks.push(block);
        if self.first || self.blocks.len() >= 32 {
            self.first = false;
            self.stopped = !(self.publish)(std::mem::take(&mut self.blocks));
        }
    }

    /// A paragraph, heading, table cell or list item starts.
    fn open_marks(&mut self) {
        self.marks.push(Marks {
            bold: self.bold,
            italic: self.italic,
            strike: self.strike,
            underline: self.underline,
            mark: self.mark,
            code: self.code,
            scripts: self.scripts.len(),
            links: self.link_stack.len(),
            anchors: self.html_anchors.len(),
        });
    }

    /// Ends what inline HTML left open in the block, so that a forgotten closing tag
    /// does not style the rest of the document. Markdown's own styles are balanced
    /// within the block; HTML blocks, which may wrap the next ones, keep theirs.
    fn close_marks(&mut self) {
        let Some(marks) = self.marks.pop() else {
            return;
        };
        self.bold = self.bold.min(marks.bold);
        self.italic = self.italic.min(marks.italic);
        self.strike = self.strike.min(marks.strike);
        self.underline = self.underline.min(marks.underline);
        self.mark = self.mark.min(marks.mark);
        self.code = self.code.min(marks.code);
        self.scripts.truncate(marks.scripts);
        self.link_stack.truncate(marks.links);
        self.html_anchors.truncate(marks.anchors);
    }

    fn set_containers(&mut self) {
        self.shared_containers = Arc::from(self.containers.as_slice());
    }

    fn footnote_number(&mut self, label: &str) -> usize {
        let next = self.footnotes.len() + 1;
        *self.footnotes.entry(label.to_owned()).or_insert(next)
    }

    /// Appends the joined text, marking GFM extended autolinks outside code and links.
    fn flush_text(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        let text = pending.replace('\t', TAB);
        if matches!(self.kind, Kind::Code(_)) {
            let tabs = pending.match_indices('\t').enumerate();
            let tabs: Vec<_> = tabs
                .map(|(before, (place, _))| place + before * (TAB.len() - 1))
                .collect();
            self.append_with_tabs(&text, false, &tabs);
            return;
        }
        if matches!(self.kind, Kind::Metadata) || !self.link_stack.is_empty() || self.code > 0 {
            self.append(&text, false);
            return;
        }
        let mut last = 0;
        for range in super::autolink::find(&text) {
            self.append(&text[last..range.start], false);
            self.link_stack.push(text[range.clone()].into());
            self.append(&text[range.clone()], false);
            self.link_stack.pop();
            last = range.end;
        }
        self.append(&text[last..], false);
    }

    /// A code block's closing line break is not an empty last line.
    fn end_code(&mut self) {
        let kept = self.text.trim_end_matches('\n').len();
        self.text.truncate(kept);
        self.spans.retain(|span| span.range.start < kept);
        for span in &mut self.spans {
            span.range.end = span.range.end.min(kept);
        }
        self.links.retain(|(range, _)| range.start < kept);
        self.flush();
    }

    /// Ends a heading under the anchor GitHub gives it.
    fn end_heading(&mut self) {
        let base = slug(&self.text);
        let count = self.slugs.entry(base.clone()).or_insert(0);
        let anchor = match *count {
            0 => base,
            n => format!("{base}-{n}"),
        };
        *count += 1;
        self.anchors.push(anchor);
        self.flush();
    }

    fn append(&mut self, value: &str, code: bool) {
        self.append_with_tabs(value, code, &[]);
    }

    /// `tabs` are where `TAB` stands for one in `value`, in order: a split cuts none.
    fn append_with_tabs(&mut self, value: &str, code: bool, mut tabs: &[usize]) {
        let mut remaining = value;
        while !remaining.is_empty() && !self.stopped && !(self.cancelled)() {
            let mut end = remaining.len().min(16 * 1024 - self.text.len());
            while !remaining.is_char_boundary(end) {
                end -= 1;
            }
            let done = value.len() - remaining.len();
            let mut here = tabs.partition_point(|tab| *tab < done + end);
            if here > 0 && tabs[here - 1] + TAB.len() > done + end {
                here -= 1;
                end = tabs[here] - done;
            }
            if end == 0 {
                // Split the native layout without ending its Markdown context.
                let kind = self.kind.clone();
                self.flush();
                self.kind = kind;
                self.continued = true;
                continue;
            }
            let start = self.text.len();
            self.text.push_str(&remaining[..end]);
            let (held, next) = tabs.split_at(here);
            self.tabs.extend(held.iter().map(|tab| start + tab - done));
            tabs = next;
            let range = start..self.text.len();
            if let Some(destination) = self.link_stack.last() {
                match self.links.last_mut() {
                    Some((last, previous))
                        if last.end == start && Arc::ptr_eq(previous, destination) =>
                    {
                        last.end = range.end
                    }
                    _ => self.links.push((range.clone(), destination.clone())),
                }
            }
            self.spans.push(Span {
                range,
                bold: self.bold > 0,
                italic: self.italic > 0,
                strike: self.strike > 0,
                underline: self.underline > 0,
                mark: self.mark > 0,
                link: !self.link_stack.is_empty(),
                code: code || self.code > 0,
                script: self.scripts.last().copied(),
                ..Default::default()
            });
            remaining = &remaining[end..];
        }
    }
}

/// Keep one parser alive so references, lists and fences span batch boundaries.
pub(super) fn parse_progressively(
    source: &str,
    path: &str,
    cancelled: &dyn Fn() -> bool,
    publish: &mut dyn FnMut(Vec<Block>) -> bool,
) {
    if cancelled() {
        return;
    }
    let mut builder = Builder {
        publish,
        cancelled,
        path,
        stopped: false,
        first: true,
        blocks: Vec::new(),
        kind: Kind::Paragraph,
        text: String::new(),
        spans: Vec::new(),
        bold: 0,
        italic: 0,
        strike: 0,
        underline: 0,
        mark: 0,
        scripts: Vec::new(),
        link_stack: Vec::new(),
        links: Vec::new(),
        code: 0,
        html_pre: false,
        html: None,
        html_anchors: Vec::new(),
        marks: Vec::new(),
        comment: false,
        align: Align::Left,
        picture_dark: None,
        details: None,
        summary: None,
        sections: Vec::new(),
        next_section: 0,
        lists: Vec::new(),
        containers: Vec::new(),
        shared_containers: Arc::from([]),
        next_quote: 0,
        marker: None,
        anchors: Vec::new(),
        slugs: HashMap::new(),
        alignments: Arc::from([]),
        pending: String::new(),
        tabs: Vec::new(),
        footnotes: HashMap::new(),
        footnote: None,
        notes: Vec::new(),
        highlighted: 0,
        continued: false,
        since_header: 0,
    };
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
    let mut image = None::<(Image, String)>;
    // The block an image interrupts: a heading or a table row goes on after it.
    let mut image_context = Kind::Paragraph;
    // Whether the image cuts that heading or row after some of it.
    let mut image_cuts = false;
    for event in Parser::new_ext(source, options) {
        if builder.stopped || cancelled() {
            return;
        }
        if builder.comment {
            // A comment inline HTML opened goes on to its `-->`.
            match &event {
                Event::Text(value) | Event::InlineHtml(value) => {
                    if let Some(end) = value.find("-->") {
                        builder.comment = false;
                        builder.pending.push_str(&value[end + 3..]);
                    }
                    continue;
                }
                Event::SoftBreak | Event::HardBreak => continue,
                _ => builder.comment = false,
            }
        }
        if let Some(html) = &mut builder.html {
            match &event {
                Event::Html(value) | Event::Text(value) => {
                    html.push_str(value);
                    continue;
                }
                Event::End(TagEnd::HtmlBlock) => {
                    let html = builder.html.take().unwrap_or_default();
                    builder.html_block(&html);
                    continue;
                }
                _ => {}
            }
        }
        if let Event::Text(value) = &event {
            if image.is_none() {
                builder.pending.push_str(value);
                continue;
            }
        } else {
            builder.flush_text();
        }
        if let Some((_, alt)) = &mut image {
            match event {
                Event::End(TagEnd::Image) => {
                    let (picture, alt) = image.take().unwrap();
                    builder.kind = Kind::Image(picture);
                    builder.append(&alt, false);
                    builder.flush();
                    if matches!(image_context, Kind::Heading(_) | Kind::TableRow(..)) {
                        builder.kind = image_context.clone();
                        builder.continued = image_cuts;
                    }
                }
                Event::Text(value) | Event::Code(value) => alt.push_str(&value),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                builder.flush();
                builder.kind = Kind::Heading(level as u8);
                builder.open_marks();
            }
            Event::End(TagEnd::Heading(_)) => {
                builder.close_marks();
                builder.end_heading();
            }
            Event::Start(Tag::Paragraph | Tag::TableCell) => builder.open_marks(),
            Event::End(TagEnd::Paragraph) => {
                builder.close_marks();
                builder.flush();
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                builder.flush();
                builder.kind = Kind::Code(match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|language| !language.is_empty())
                        .map(Arc::from),
                    CodeBlockKind::Indented => None,
                });
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                builder.flush();
                builder.kind = Kind::Metadata;
            }
            Event::End(TagEnd::MetadataBlock(_)) => builder.end_code(),
            Event::Start(Tag::HtmlBlock) => {
                builder.flush();
                builder.html = Some(String::new());
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image_context = builder.kind.clone();
                image_cuts = builder.continued || !builder.text.is_empty();
                builder.flush();
                let picture = Image {
                    path: local_image(path, &dest_url),
                    ..Default::default()
                };
                image = Some((picture, String::new()));
            }
            Event::Start(Tag::Strong) => builder.bold += 1,
            Event::End(TagEnd::Strong) => builder.bold = builder.bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => builder.italic += 1,
            Event::End(TagEnd::Emphasis) => builder.italic = builder.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => builder.strike += 1,
            Event::End(TagEnd::Strikethrough) => builder.strike = builder.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                builder.link_stack.push(Arc::from(dest_url.as_ref()))
            }
            Event::End(TagEnd::Link) => {
                builder.link_stack.pop();
            }
            Event::Start(Tag::List(start)) => {
                builder.flush();
                builder.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                builder.flush();
                builder.lists.pop();
            }
            Event::Start(Tag::Item) => {
                builder.flush();
                let (marker, ordered) = match builder.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = Marker::Number(*number);
                        *number = number.saturating_add(1);
                        (marker, true)
                    }
                    _ => (Marker::Bullet, false),
                };
                builder.marker = Some(marker);
                builder.containers.push(Container::Item { ordered });
                builder.set_containers();
                // A tight list's items hold their text without a paragraph.
                builder.open_marks();
            }
            Event::End(TagEnd::Item) => {
                builder.close_marks();
                builder.flush();
                builder.containers.pop();
                builder.set_containers();
            }
            Event::Start(Tag::BlockQuote(alert)) => {
                builder.flush();
                // A nested quote keeps the color of the alert around it.
                let outer = builder
                    .containers
                    .iter()
                    .rev()
                    .find_map(|container| match container {
                        Container::Quote { alert, .. } => Some(*alert),
                        Container::Item { .. } => None,
                    });
                let id = builder.next_quote;
                builder.next_quote += 1;
                builder.containers.push(Container::Quote {
                    id,
                    alert: alert.or(outer.flatten()),
                });
                builder.set_containers();
                if let Some(alert) = alert {
                    builder.kind = Kind::AlertTitle(alert);
                    builder.flush();
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                builder.flush();
                builder.containers.pop();
                builder.set_containers();
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                builder.flush();
                let number = builder.footnote_number(&label);
                builder.footnote = Some(number);
                builder.anchors.push(footnote_anchor(number));
                builder.append(&format!("{number}. "), false);
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                builder.flush();
                builder.footnote = None;
            }
            Event::FootnoteReference(label) => {
                let number = builder.footnote_number(&label);
                builder
                    .link_stack
                    .push(format!("#{}", footnote_anchor(number)).into());
                builder.scripts.push(Script::Super);
                builder.append(&number.to_string(), false);
                builder.scripts.pop();
                builder.link_stack.pop();
            }
            Event::Start(Tag::Table(alignments)) => {
                builder.flush();
                builder.alignments = alignments.into();
            }
            Event::Start(Tag::TableHead) => {
                builder.flush();
                builder.kind = Kind::TableRow(true, builder.alignments.clone());
                builder.bold += 1;
            }
            Event::Start(Tag::TableRow) => {
                builder.flush();
                builder.kind = Kind::TableRow(false, builder.alignments.clone());
            }
            Event::End(TagEnd::TableHead) => {
                builder.flush();
                builder.bold = builder.bold.saturating_sub(1);
            }
            Event::End(TagEnd::TableCell) => {
                builder.close_marks();
                builder.append("\t", false);
            }
            Event::End(TagEnd::CodeBlock) => builder.end_code(),
            Event::End(TagEnd::TableRow) => builder.flush(),
            Event::Code(value) => builder.append(&value, true),
            Event::SoftBreak => builder.append(
                if matches!(builder.kind, Kind::Code(_) | Kind::Metadata) {
                    "\n"
                } else {
                    " "
                },
                false,
            ),
            Event::HardBreak => builder.append("\n", false),
            Event::TaskListMarker(checked) => {
                // A task item shows its box in place of the bullet, like GitHub.
                if builder.marker.is_some() {
                    builder.marker = Some(Marker::Task(checked));
                } else {
                    builder.append(if checked { "☑ " } else { "☐ " }, false);
                }
            }
            Event::Rule => {
                builder.flush();
                builder.kind = Kind::Rule;
                builder.flush();
            }
            Event::InlineHtml(value) => builder.inline_html(&value),
            Event::Html(value) => builder.html_block(&value),
            _ => {}
        }
    }
    builder.flush_text();
    builder.flush();
    if !builder.notes.is_empty() && !builder.stopped && !cancelled() {
        // Footnotes close the document, in reference order, like on GitHub.
        let mut notes = std::mem::take(&mut builder.notes);
        notes.sort_by_key(|(number, _)| *number);
        builder.blocks.push(Block {
            kind: Kind::Rule,
            text: String::new(),
            spans: Vec::new(),
            containers: Arc::from([]),
            marker: None,
            links: Vec::new(),
            anchors: Vec::new(),
            section: None,
            continued: false,
            table_row: 0,
            tabs: Vec::new(),
        });
        builder
            .blocks
            .extend(notes.into_iter().map(|(_, block)| block));
    }
    if !builder.stopped && !cancelled() && !builder.blocks.is_empty() {
        (builder.publish)(builder.blocks);
    }
}

#[cfg(test)]
fn parse(source: &str, path: &str) -> (Vec<Block>, bool) {
    let mut blocks = Vec::new();
    parse_progressively(source, path, &|| false, &mut |batch| {
        blocks.extend(batch);
        true
    });
    (blocks, false)
}

#[cfg(test)]
#[path = "tests/parse.rs"]
mod tests;
