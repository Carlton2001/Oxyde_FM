//! Bounded syntax analysis, performed in the background, never during render.
use std::{
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{Color, StyleModifier, Theme, ThemeItem},
    parsing::{SyntaxDefinition, SyntaxReference, SyntaxSet},
};
mod fences;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_SPANS: usize = 1_000_000;
/// PowerShell from `vendor/syntaxes`, compiled ahead of time by `scripts/syntax-dump`
/// so that no YAML parser ships; two-face leaves it out with the Rust regex backend.
const EXTRA_SYNTAXES: &[u8] =
    include_bytes!("../../../../../vendor/syntaxes/extra-syntaxes.packdump");
/// Name, BLAKE3 of the source grammar and its compiled definition.
type ExtraSyntaxes = Vec<(String, String, SyntaxDefinition)>;
/// Suffixes and Markdown fence names read with another grammar. bat's TypeScript
/// compiles to about 70 MiB of automata with the Rust regex backend; JavaScript
/// covers its comments, strings, numbers and shared keywords.
const ALIASES: &[(&str, &str)] = &[
    ("xaml", "xml"),
    ("csproj", "xml"),
    ("vcxproj", "xml"),
    ("ts", "js"),
    ("mts", "js"),
    ("cts", "js"),
    ("tsx", "js"),
    ("jsx", "js"),
    ("typescript", "js"),
];
/// Syntect reads these as Ruby Haml and Bash; bat has their own grammars.
const BAT_FIRST: &[&str] = &["sass", "fish"];
/// Never chosen, even through a first line or a fence name.
const EXCLUDED: &[&str] = &["TypeScript", "TypeScriptReact"];
/// Each regex compiles on its first use, up to tens of MiB for a rich grammar.
/// They stay compiled between files, then are freed once unused this long.
const IDLE_RELEASE: Duration = Duration::from_secs(30);

/// Three packs searched in order, never merged: linking them into one set would
/// load every grammar at once, while each pack loads a grammar on first use.
struct Syntaxes {
    /// Syntect's own pack: its grammars compile far smaller than bat's newer ones.
    syntect: SyntaxSet,
    extra: SyntaxSet,
    /// bat's pack, for the languages the first two lack.
    bat: SyntaxSet,
}

impl Syntaxes {
    fn load() -> Self {
        crate::ui::memory_diagnostics::checkpoint("syntax-initialization-start");
        let mut extra = SyntaxSet::new().into_builder();
        match syntect::dumps::from_reader::<ExtraSyntaxes, _>(EXTRA_SYNTAXES) {
            Ok(syntaxes) => {
                for (_, _, syntax) in syntaxes {
                    extra.add(syntax);
                }
            }
            Err(error) => log::error!("Cannot load the embedded syntaxes: {error}"),
        }
        let syntaxes = Self {
            syntect: SyntaxSet::load_defaults_newlines(),
            extra: extra.build(),
            bat: two_face::syntax::extra_newlines(),
        };
        crate::ui::memory_diagnostics::checkpoint("syntax-initialization-complete");
        syntaxes
    }

    /// The first pack where `lookup` finds an allowed grammar, with that pack.
    fn find<'a>(
        &'a self,
        lookup: impl Fn(&'a SyntaxSet) -> Option<&'a SyntaxReference>,
    ) -> Option<(&'a SyntaxSet, &'a SyntaxReference)> {
        [&self.syntect, &self.extra, &self.bat]
            .into_iter()
            .find_map(|set| {
                lookup(set)
                    .filter(|syntax| !EXCLUDED.contains(&syntax.name.as_str()))
                    .map(|syntax| (set, syntax))
            })
    }

    fn for_file(&self, path: &str, text: &str) -> Option<(&SyntaxSet, &SyntaxReference)> {
        let path = std::path::Path::new(path);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        BAT_FIRST
            .iter()
            .any(|preferred| extension.eq_ignore_ascii_case(preferred))
            .then(|| self.bat.find_syntax_by_extension(extension))
            .flatten()
            .map(|syntax| (&self.bat, syntax))
            .or_else(|| self.find(|set| set.find_syntax_by_extension(name)))
            .or_else(|| {
                ALIASES
                    .iter()
                    .find(|(from, _)| extension.eq_ignore_ascii_case(from))
                    .and_then(|(_, to)| self.find(|set| set.find_syntax_by_extension(to)))
            })
            .or_else(|| self.find(|set| set.find_syntax_by_extension(extension)))
            .or_else(|| self.find(|set| set.find_syntax_by_token(extension)))
            .or_else(|| {
                text.lines()
                    .next()
                    .filter(|line| line.len() <= MAX_LINE_BYTES)
                    .and_then(|line| self.find(|set| set.find_syntax_by_first_line(line)))
            })
    }
}

/// The packs and when an analysis last asked for them.
static CACHE: Mutex<Option<(Arc<Syntaxes>, Instant)>> = Mutex::new(None);

fn cache() -> MutexGuard<'static, Option<(Arc<Syntaxes>, Instant)>> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn syntaxes() -> Arc<Syntaxes> {
    let mut cache = cache();
    let syntaxes = match &*cache {
        Some((syntaxes, _)) => syntaxes.clone(),
        None => {
            release_when_idle();
            Arc::new(Syntaxes::load())
        }
    };
    *cache = Some((syntaxes.clone(), Instant::now()));
    syntaxes
}

/// Frees the packs once no analysis holds them and none asked for them during
/// `IDLE_RELEASE`. The next analysis loads them again in a few milliseconds and
/// compiles its grammar anew.
fn release_when_idle() {
    let watcher = std::thread::Builder::new()
        .name("syntax-release".into())
        .spawn(|| loop {
            let wait = {
                let mut cache = cache();
                let Some((syntaxes, used)) = &*cache else {
                    return;
                };
                let idle = used.elapsed();
                if idle >= IDLE_RELEASE && Arc::strong_count(syntaxes) == 1 {
                    let released = cache.take();
                    drop(cache);
                    drop(released);
                    oxyde_lib::platform::platform().return_freed_memory();
                    crate::ui::memory_diagnostics::checkpoint("syntax-released");
                    return;
                }
                IDLE_RELEASE
                    .saturating_sub(idle)
                    .max(Duration::from_secs(1))
            };
            std::thread::sleep(wait);
        });
    if let Err(error) = watcher {
        log::warn!("Compiled syntaxes stay in memory: {error}");
    }
}

#[derive(Clone)]
pub(super) struct Span {
    pub(super) range: Range<usize>,
    pub(super) kind: u8,
}

/// Loads the packs before the first file needs them.
#[cfg(all(test, target_os = "windows"))]
pub(super) fn warm() {
    syntaxes();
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
    mut publish: impl FnMut(Vec<Span>) -> bool,
) {
    // A first chunk small enough to cover the opening screen almost at once.
    const FIRST_CHUNK: Duration = Duration::from_millis(10);
    const CHUNK: Duration = Duration::from_millis(80);
    if text.len() > MAX_BYTES {
        return;
    }
    let syntaxes = syntaxes();
    let Some((set, syntax)) = syntaxes.for_file(path, text) else {
        return;
    };
    // RGB values encode categories only; render resolves the current Oxyde
    // theme on every frame, so switching themes never requires another parse.
    let mut theme = Theme::default();
    for (scope, kind) in [
        ("comment", 1),
        ("string", 2),
        ("constant", 3),
        ("keyword, storage", 4),
        ("entity.name, support", 5),
        ("variable", 7),
        ("invalid", 6),
        // Markdown source, as MDen colors it.
        (
            "markup.heading, markup.list.numbered.bullet, markup.list.unnumbered.bullet, punctuation.definition.blockquote",
            8,
        ),
        ("markup.bold", 9),
        ("markup.italic", 10),
        ("markup.raw.inline", 2),
        ("meta.link, meta.image, markup.underline.link", 4),
        (
            "punctuation.definition.bold, punctuation.definition.italic, punctuation.definition.raw.code-fence",
            1,
        ),
        ("entity.name.section.markdown", 8),
        ("text.html.markdown meta.tag", 1),
        ("text.html.markdown entity.name.tag", 4),
        ("text.html.markdown entity.other.attribute-name", 7),
    ] {
        theme.scopes.push(ThemeItem {
            scope: scope.parse().expect("static syntax selector"),
            style: StyleModifier {
                foreground: Some(Color {
                    r: kind,
                    g: 0,
                    b: 0,
                    a: 255,
                }),
                ..Default::default()
            },
        });
    }
    let mut highlighter = HighlightLines::new(syntax, &theme);
    let mut fences = (syntax.name == "Markdown").then(|| fences::Fences::find(text, budget));
    let started = Instant::now();
    let mut published = started;
    let mut interval = FIRST_CHUNK;
    let mut count = 0;
    let mut spans = Vec::new();
    let mut offset = 0;
    for line in syntect::util::LinesWithEndings::from(text) {
        // Stop at a whole logical line: a partial parse cannot preserve context.
        if line.len() > MAX_LINE_BYTES || budget.is_some_and(|budget| started.elapsed() > budget) {
            break;
        }
        let Ok(parts) = highlighter.highlight_line(line, set) else {
            break;
        };
        let first = spans.len();
        for (style, part) in parts {
            let end = offset + part.len();
            if style.foreground.g == 0
                && style.foreground.b == 0
                && (1..=10).contains(&style.foreground.r)
                && fences
                    .as_mut()
                    .is_none_or(|fences| fences.outside(&(offset..end)))
            {
                spans.push(Span {
                    range: offset..end,
                    kind: style.foreground.r,
                });
            }
            offset = end;
        }
        if let Some(fences) = &mut fences {
            fences.take_before(text, offset, &mut spans);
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

#[cfg(test)]
#[path = "../tests/syntax.rs"]
mod tests;
