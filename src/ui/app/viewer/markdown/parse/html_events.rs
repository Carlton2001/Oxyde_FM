//! Raw HTML read into blocks: the elements GitHub renders in READMEs take
//! their style, comments vanish, and any other tag stays literal.
use super::{
    super::html::{self, decode_entities, Tag, Token},
    local_image, Align, Builder, Image, Kind, Script, Section, Width,
};

const CODE_TAGS: [&str; 5] = ["code", "kbd", "samp", "tt", "var"];

impl Builder<'_> {
    /// One inline HTML piece: a tag, or the start of a comment.
    pub(super) fn inline_html(&mut self, value: &str) {
        if value.starts_with("<!--") && !value.contains("-->") {
            self.comment = true;
            return;
        }
        self.html_tokens(value, false);
    }

    /// A whole HTML block, read once its last line is in.
    pub(super) fn html_block(&mut self, value: &str) {
        self.html_tokens(value, true);
        // A `<summary>` belongs to the block that opens its `<details>`.
        self.open_pending_details(String::new());
        if !self.html_pre {
            self.flush();
            self.align = Align::Left;
        }
    }

    fn html_tokens(&mut self, value: &str, block: bool) {
        for token in html::tokens(value) {
            match token {
                Token::Comment => {}
                Token::Text(text) => self.html_text(text, block),
                Token::Tag(tag) => self.html_tag(&tag, block),
            }
        }
    }

    fn html_text(&mut self, text: &str, block: bool) {
        if let Some(summary) = &mut self.summary {
            summary.push_str(&decode_entities(text));
            return;
        }
        if self.html_pre {
            self.append(&decode_entities(text), false);
            return;
        }
        if !block {
            self.append(&decode_entities(text), false);
            return;
        }
        // Outside `<pre>`, HTML folds its white space.
        let mut folded = String::with_capacity(text.len());
        for (index, word) in text.split_whitespace().enumerate() {
            if index > 0 || text.starts_with(char::is_whitespace) {
                folded.push(' ');
            }
            folded.push_str(word);
        }
        if text.ends_with(char::is_whitespace) && !folded.is_empty() {
            folded.push(' ');
        }
        if self.text.is_empty() || self.text.ends_with('\n') {
            folded = folded.trim_start().to_owned();
        }
        if folded.is_empty() {
            return;
        }
        self.open_pending_details(String::new());
        self.append(&decode_entities(&folded), false);
    }

    fn html_tag(&mut self, tag: &Tag, block: bool) {
        let open = !tag.closing;
        let name = tag.name.as_str();
        if self.html_pre && !matches!(name, "pre") && !CODE_TAGS.contains(&name) {
            self.append(tag.raw, false);
            return;
        }
        if name == "summary" && block {
            if open && self.details.is_some() {
                self.summary = Some(String::new());
            } else if !open {
                if let Some(label) = self.summary.take() {
                    self.open_pending_details(
                        label.split_whitespace().collect::<Vec<_>>().join(" "),
                    );
                }
            }
            return;
        }
        if self.summary.is_some() {
            // Only the text of a summary is kept.
            if name == "br" {
                if let Some(summary) = self.summary.as_mut() {
                    summary.push(' ');
                }
            }
            return;
        }
        if name != "details" {
            self.open_pending_details(String::new());
        }
        let count = |counter: &mut usize| {
            if open {
                *counter += 1;
            } else {
                *counter = counter.saturating_sub(1);
            }
        };
        match name {
            "br" => self.append("\n", false),
            "details" if block => {
                self.open_pending_details(String::new());
                self.flush();
                if open {
                    self.details = Some(tag.attribute("open").is_some());
                } else {
                    self.sections.pop();
                }
            }
            "pre" if block => {
                if open {
                    self.flush();
                    self.kind = Kind::Code(None);
                    self.html_pre = true;
                } else {
                    self.html_pre = false;
                    self.end_code();
                }
            }
            "hr" => {
                self.flush();
                self.kind = Kind::Rule;
                self.flush();
            }
            "img" => self.html_image(tag),
            "picture" => self.picture_dark = None,
            "source" => {
                let dark = tag
                    .attribute("media")
                    .is_some_and(|media| media.contains("prefers-color-scheme: dark"));
                if dark {
                    self.picture_dark = tag.attribute("srcset").and_then(|set| {
                        set.split(',')
                            .next()?
                            .split_whitespace()
                            .next()
                            .map(str::to_owned)
                    });
                }
            }
            "p" | "div" if block => {
                self.flush();
                self.align = match tag.attribute("align").as_deref() {
                    Some(align) if open && align.eq_ignore_ascii_case("center") => Align::Center,
                    Some(align) if open && align.eq_ignore_ascii_case("right") => Align::Right,
                    _ => Align::Left,
                };
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if block => {
                if open {
                    self.flush();
                    self.kind = Kind::Heading(name.as_bytes()[1] - b'0');
                } else {
                    self.end_heading();
                }
            }
            "a" => {
                if open {
                    let href = tag.attribute("href");
                    if let Some(name) = tag.attribute("name").or_else(|| tag.attribute("id")) {
                        self.anchors.push(name);
                    }
                    self.html_anchors.push(href.is_some());
                    if let Some(href) = href {
                        self.link_stack.push(href.into());
                    }
                } else if self.html_anchors.pop() == Some(true) {
                    self.link_stack.pop();
                }
            }
            "b" | "strong" => count(&mut self.bold),
            "i" | "em" => count(&mut self.italic),
            "s" | "del" | "strike" => count(&mut self.strike),
            "ins" | "u" => count(&mut self.underline),
            "mark" => count(&mut self.mark),
            "sub" | "sup" => {
                if open {
                    self.scripts.push(if name == "sub" {
                        Script::Sub
                    } else {
                        Script::Super
                    });
                } else {
                    self.scripts.pop();
                }
            }
            "span" | "center" | "p" | "div" => {}
            name if CODE_TAGS.contains(&name) => count(&mut self.code),
            _ => self.append(tag.raw, true),
        }
    }

    /// Opens the section a `<details>` started, under `label`.
    fn open_pending_details(&mut self, label: String) {
        let Some(open) = self.details.take() else {
            return;
        };
        self.summary = None;
        self.flush();
        let id = self.next_section;
        self.next_section += 1;
        self.kind = Kind::Summary(Section {
            id,
            parent: self.sections.last().copied(),
            open,
        });
        self.append(&label, false);
        self.flush();
        self.sections.push(id);
    }

    /// An `<img>` becomes an image block; a heading or row goes on after it.
    fn html_image(&mut self, tag: &Tag) {
        let context = self.kind.clone();
        self.flush();
        let local =
            |source: Option<String>| source.and_then(|source| local_image(self.path, &source));
        let width = tag.attribute("width").and_then(|width| {
            let width = width.trim();
            match width.strip_suffix('%') {
                Some(percent) => percent.trim().parse().ok().map(Width::Percent),
                None => width
                    .trim_end_matches("px")
                    .trim()
                    .parse()
                    .ok()
                    .map(Width::Pixels),
            }
        });
        let align = match tag.attribute("align").as_deref() {
            Some(align) if align.eq_ignore_ascii_case("center") => Align::Center,
            Some(align) if align.eq_ignore_ascii_case("right") => Align::Right,
            _ => self.align,
        };
        let image = Image {
            path: local(tag.attribute("src")),
            dark: local(self.picture_dark.take()),
            width: width.filter(|width| {
                let (Width::Pixels(value) | Width::Percent(value)) = *width;
                value > 0.0
            }),
            align,
        };
        self.kind = Kind::Image(image);
        self.append(&tag.attribute("alt").unwrap_or_default(), false);
        self.flush();
        if matches!(context, Kind::Heading(_) | Kind::TableRow(..)) {
            self.kind = context;
        }
    }
}
