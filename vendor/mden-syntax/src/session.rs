//! Line by line colouring, which can stop and resume at any line start.
use crate::{Grammar, Kind, MAX_LINE_BYTES, Span};
use std::sync::{Arc, LazyLock};
use syntect::{
    highlighting::{
        Color, HighlightIterator, HighlightState, Highlighter, StyleModifier, Theme, ThemeItem,
    },
    parsing::{ParseState, ScopeStack},
};

/// The colour of each category is its `Kind` in the red channel.
static THEME: LazyLock<Theme> = LazyLock::new(|| {
    let mut theme = Theme::default();
    for (scope, kind) in [
        ("comment", Kind::Comment),
        ("string", Kind::String),
        ("constant", Kind::Constant),
        ("keyword, storage", Kind::Keyword),
        ("entity.name, support", Kind::Name),
        ("variable", Kind::Variable),
        ("invalid", Kind::Invalid),
        // Markdown source, as MDen colours it.
        (
            "markup.heading, markup.list.numbered.bullet, markup.list.unnumbered.bullet, punctuation.definition.blockquote",
            Kind::Heading,
        ),
        ("markup.bold", Kind::Bold),
        ("markup.italic", Kind::Italic),
        ("markup.raw.inline", Kind::String),
        (
            "meta.link, meta.image, markup.underline.link",
            Kind::Keyword,
        ),
        (
            "punctuation.definition.bold, punctuation.definition.italic, punctuation.definition.raw.code-fence",
            Kind::Comment,
        ),
        ("entity.name.section.markdown", Kind::Heading),
        ("text.html.markdown meta.tag", Kind::Comment),
        ("text.html.markdown entity.name.tag", Kind::Keyword),
        (
            "text.html.markdown entity.other.attribute-name",
            Kind::Variable,
        ),
    ] {
        theme.scopes.push(ThemeItem {
            scope: scope.parse().expect("static syntax selector"),
            style: StyleModifier {
                foreground: Some(Color {
                    r: kind as u8,
                    g: 0,
                    b: 0,
                    a: 255,
                }),
                ..Default::default()
            },
        });
    }
    theme
});
static HIGHLIGHTER: LazyLock<Highlighter<'static>> = LazyLock::new(|| Highlighter::new(&THEME));

/// Colours the lines of a text one after another.
pub struct Session {
    grammar: Arc<Grammar>,
    parse: ParseState,
    highlight: HighlightState,
    /// A line ending in `\r\n`, as the grammars read it.
    normalized: String,
}

impl Session {
    /// Starts at the first line of a text.
    pub fn start(grammar: Arc<Grammar>) -> Self {
        Self {
            parse: ParseState::new(grammar.syntax()),
            highlight: HighlightState::new(&HIGHLIGHTER, ScopeStack::new()),
            normalized: String::new(),
            grammar,
        }
    }

    /// Starts again where `state` was saved, with the grammar of that session.
    pub fn resume(grammar: Arc<Grammar>, state: &State) -> Self {
        Self {
            grammar,
            parse: state.parse.clone(),
            highlight: state.highlight.clone(),
            normalized: String::new(),
        }
    }

    /// The state before the next line.
    pub fn state(&self) -> State {
        State {
            parse: self.parse.clone(),
            highlight: self.highlight.clone(),
        }
    }

    /// Whether the session is in `state`: the lines that followed it keep their colours.
    pub fn is_at(&self, state: &State) -> bool {
        self.parse == state.parse && self.highlight == state.highlight
    }

    /// Colours `line`, with its line break, found at byte `offset`. Returns
    /// false for a line over `MAX_LINE_BYTES`, or when the grammar fails.
    pub fn line(&mut self, line: &str, offset: usize, spans: &mut Vec<Span>) -> bool {
        if line.len() > MAX_LINE_BYTES {
            return false;
        }
        // The grammars expect `\n`: before `\r`, `$` would not match.
        let content = line.strip_suffix("\r\n");
        let line = if let Some(content) = content {
            self.normalized.clear();
            self.normalized.push_str(content);
            self.normalized.push('\n');
            &self.normalized
        } else {
            line
        };
        let Ok(operations) = self.parse.parse_line(line, &self.grammar.set) else {
            return false;
        };
        let line_end = offset + line.len();
        let mut start = offset;
        for (style, part) in
            HighlightIterator::new(&mut self.highlight, &operations, line, &HIGHLIGHTER)
        {
            let mut end = start + part.len();
            if content.is_some() && end == line_end {
                end += 1;
            }
            if style.foreground.g == 0
                && style.foreground.b == 0
                && let Some(kind) = Kind::from_category(style.foreground.r)
            {
                spans.push(Span {
                    range: start..end,
                    kind,
                });
            }
            start = end;
        }
        true
    }
}

/// Syntect's state at the start of a line.
#[derive(Clone)]
pub struct State {
    parse: ParseState,
    highlight: HighlightState,
}

// SAFETY: with Oniguruma, a parse state can keep the captures of a match in an `onig::Region`,
// which owns its buffers and frees them when dropped. Nothing ties them to the creating thread,
// so a full analysis can hand its states over to the thread that renders.
unsafe impl Send for State {}
