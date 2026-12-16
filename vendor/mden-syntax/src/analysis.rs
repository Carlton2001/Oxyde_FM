//! Whole-text analysis, published in chunks.
use crate::{Grammar, MAX_BYTES, MAX_SPANS, Session, Span, grammar};
use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

/// Code that another grammar colours inside a text, such as the fenced code
/// blocks of Markdown.
pub trait Embeds {
    /// Whether a span of the outer grammar lies outside every embedded code.
    /// Spans are tested in source order.
    fn outside(&mut self, range: &Range<usize>) -> bool;
    /// Moves into `spans`, in order, the embedded spans that start before `end`.
    fn take_before(&mut self, text: &str, end: usize, spans: &mut Vec<Span>);
}

/// The spans of `text` read with the grammar of `path` (see [`grammar`]).
pub fn highlight(path: &str, text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    if text.len() > MAX_BYTES {
        return spans;
    }
    if let Some(grammar) = grammar(path, text) {
        analyse(grammar, text, None, None, |chunk| {
            spans.extend(chunk);
            true
        });
    }
    spans
}

/// Colours `text` and publishes its spans in chunks, the start first, so that
/// the visible lines are coloured without waiting for the rest. Stops at the
/// first whole line past `budget`, at a line over `MAX_LINE_BYTES`, after
/// `MAX_SPANS` spans, or once `publish` returns false. A text over `MAX_BYTES`
/// stays plain.
pub fn analyse(
    grammar: Arc<Grammar>,
    text: &str,
    budget: Option<Duration>,
    mut embeds: Option<&mut dyn Embeds>,
    mut publish: impl FnMut(Vec<Span>) -> bool,
) {
    // A first chunk small enough to cover the opening screen almost at once.
    const FIRST_CHUNK: Duration = Duration::from_millis(10);
    const CHUNK: Duration = Duration::from_millis(80);
    if text.len() > MAX_BYTES {
        return;
    }
    let mut session = Session::start(grammar);
    let started = Instant::now();
    let mut published = started;
    let mut interval = FIRST_CHUNK;
    let mut count = 0;
    let mut spans = Vec::new();
    let mut offset = 0;
    for line in syntect::util::LinesWithEndings::from(text) {
        if budget.is_some_and(|budget| started.elapsed() > budget) {
            break;
        }
        let first = spans.len();
        if !session.line(line, offset, &mut spans) {
            break;
        }
        offset += line.len();
        if let Some(embeds) = embeds.as_deref_mut() {
            let mut kept = first;
            for index in first..spans.len() {
                if embeds.outside(&spans[index].range) {
                    spans.swap(kept, index);
                    kept += 1;
                }
            }
            spans.truncate(kept);
            embeds.take_before(text, offset, &mut spans);
            spans[first..].sort_by_key(|span| span.range.start);
        }
        count += spans.len() - first;
        if count >= MAX_SPANS {
            spans.truncate(spans.len() - (count - MAX_SPANS));
            publish(spans);
            return;
        }
        if published.elapsed() > interval {
            if !publish(std::mem::take(&mut spans)) {
                return;
            }
            published = Instant::now();
            interval = CHUNK;
        }
    }
    publish(spans);
}
