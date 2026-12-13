//! Fenced code in Markdown source, colored by its own language as rendered
//! Markdown colors it. pulldown-cmark finds the blocks, nested in lists and
//! quotes too; the Markdown grammar's spans inside them are dropped.
use super::Span;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{collections::VecDeque, ops::Range, time::Duration};

struct Block {
    language: String,
    /// Source ranges of the code, one per text event, in order.
    pieces: Vec<Range<usize>>,
}

impl Block {
    /// The code analysed as one text, its spans mapped back to the source.
    fn spans(&self, text: &str, budget: Option<Duration>) -> Vec<Span> {
        let code: String = self
            .pieces
            .iter()
            .map(|piece| &text[piece.clone()])
            .collect();
        let tokens = super::highlight_within(&format!("block.{}", self.language), &code, budget);
        let mut spans = Vec::new();
        let mut local = 0;
        for piece in &self.pieces {
            let range = local..local + piece.len();
            local = range.end;
            let first = tokens.partition_point(|token| token.range.end <= range.start);
            for token in tokens[first..]
                .iter()
                .take_while(|token| token.range.start < range.end)
            {
                let start = piece.start + token.range.start.max(range.start) - range.start;
                let end = piece.start + token.range.end.min(range.end) - range.start;
                spans.push(Span {
                    range: start..end,
                    kind: token.kind,
                });
            }
        }
        spans
    }
}

pub(super) struct Fences {
    /// Blocks with a language, not analysed yet.
    blocks: VecDeque<Block>,
    /// The code ranges of every fenced block, in source order.
    code: Vec<Range<usize>>,
    /// The first code range not wholly before the last Markdown span tested.
    cursor: usize,
    /// Spans of analysed blocks not handed over yet.
    pending: VecDeque<Span>,
    budget: Option<Duration>,
}

impl Fences {
    pub(super) fn find(text: &str, budget: Option<Duration>) -> Self {
        // The extensions of rendered Markdown, which shape where blocks start.
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_GFM;
        let mut blocks = VecDeque::new();
        let mut code = Vec::new();
        let mut current = None::<Block>;
        for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
            match event {
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                    current = Some(Block {
                        language: info.split_whitespace().next().unwrap_or("").to_owned(),
                        pieces: Vec::new(),
                    });
                }
                Event::Text(_) => {
                    if let Some(block) = &mut current {
                        block.pieces.push(range);
                    }
                }
                Event::End(TagEnd::CodeBlock) => {
                    if let Some(block) = current.take() {
                        code.extend(block.pieces.iter().cloned());
                        if !block.language.is_empty() && !block.pieces.is_empty() {
                            blocks.push_back(block);
                        }
                    }
                }
                _ => {}
            }
        }
        Self {
            blocks,
            code,
            cursor: 0,
            pending: VecDeque::new(),
            budget,
        }
    }

    /// Whether a Markdown span lies outside every fenced code. Spans are
    /// tested in source order.
    pub(super) fn outside(&mut self, span: &Range<usize>) -> bool {
        while self
            .code
            .get(self.cursor)
            .is_some_and(|code| code.end <= span.start)
        {
            self.cursor += 1;
        }
        self.code
            .get(self.cursor)
            .is_none_or(|code| code.start >= span.end)
    }

    /// Moves into `spans` the code spans starting before `end`, analysing
    /// each block once the source reaches it.
    pub(super) fn take_before(&mut self, text: &str, end: usize, spans: &mut Vec<Span>) {
        while self
            .blocks
            .front()
            .is_some_and(|block| block.pieces[0].start < end)
        {
            let block = self.blocks.pop_front().expect("front block");
            self.pending.extend(block.spans(text, self.budget));
        }
        while self
            .pending
            .front()
            .is_some_and(|span| span.range.start < end)
        {
            spans.extend(self.pending.pop_front());
        }
    }
}
