//! Bounded syntax analysis, performed in the background, never during render.
//! MDen's `mden-syntax` crate, vendored in `vendor/mden-syntax`, finds and
//! releases the grammars; Oxyde adds the fenced code of Markdown files.
use mden_syntax::{Embeds, Event};
pub(super) use mden_syntax::{Kind, Span};
use std::{sync::Once, time::Duration};
mod fences;

/// Hands the pages of released grammars back to the system and records the
/// engine's memory steps for the diagnostics.
fn observe(event: Event) {
    use crate::ui::memory_diagnostics::checkpoint;
    match event {
        Event::PacksLoading => checkpoint("syntax-initialization-start"),
        Event::PacksLoaded => checkpoint("syntax-initialization-complete"),
        Event::Released => {
            oxyde_lib::platform::platform().return_freed_memory();
            checkpoint("syntax-released");
        }
        Event::NoRelease(error) => log::warn!("Compiled syntaxes stay in memory: {error}"),
    }
}

/// Loads the search packs before the first file needs them.
#[cfg(all(test, target_os = "windows"))]
pub(super) fn warm() {
    mden_syntax::grammar("warm.rs", "");
}

/// Whole-file analysis.
#[cfg(test)]
pub(super) fn highlight(path: &str, text: &str) -> Vec<Span> {
    highlight_within(path, text, None)
}

/// Analysis stopping at the first whole line past `budget`, for callers that
/// wait on the result.
pub(super) fn highlight_within(path: &str, text: &str, budget: Option<Duration>) -> Vec<Span> {
    let mut spans = Vec::new();
    analyse(path, text, budget, |chunk| {
        spans.extend(chunk);
        true
    });
    spans
}

/// Whole-file analysis published in chunks, the start of the file first, so the
/// visible rows are coloured without waiting for the rest. `publish` returns
/// false once nobody listens, which stops the analysis.
pub(super) fn highlight_progressively(
    path: &str,
    text: &str,
    publish: impl FnMut(Vec<Span>) -> bool,
) {
    analyse(path, text, None, publish);
}

fn analyse(
    path: &str,
    text: &str,
    budget: Option<Duration>,
    publish: impl FnMut(Vec<Span>) -> bool,
) {
    static OBSERVED: Once = Once::new();
    OBSERVED.call_once(|| {
        mden_syntax::observe(observe);
    });
    if text.len() > mden_syntax::MAX_BYTES {
        return;
    }
    let Some(grammar) = mden_syntax::grammar(path, text) else {
        return;
    };
    let mut fences = (grammar.name() == "Markdown").then(|| fences::Fences::find(text, budget));
    mden_syntax::analyse(
        grammar,
        text,
        budget,
        fences.as_mut().map(|fences| fences as &mut dyn Embeds),
        publish,
    );
}

#[cfg(test)]
#[path = "../tests/syntax.rs"]
mod tests;
