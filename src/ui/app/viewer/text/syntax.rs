//! Bounded syntax analysis, performed in the background, never during render.
use std::{
    ops::Range,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{Color, StyleModifier, Theme, ThemeItem},
    parsing::{SyntaxReference, SyntaxSet},
};
mod fences;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_SPANS: usize = 1_000_000;
/// Suffixes and code block languages read with another grammar, found by
/// extension or name.
const ALIASES: &[(&str, &str)] = &[
    ("xaml", "xml"),
    ("csproj", "xml"),
    ("vcxproj", "xml"),
    // Code block languages that no grammar lists.
    ("batch", "bat"),
    ("csharp", "cs"),
    ("docker", "dockerfile"),
    ("golang", "go"),
    ("jsonc", "json"),
    ("objc", "objective-c"),
    ("pwsh", "ps1"),
    ("shell", "sh"),
];
/// Syntect reads these as Ruby Haml and Bash; bat has their own grammars.
const BAT_FIRST: &[&str] = &["sass", "fish"];
/// Each regex compiles on its first use, a few MiB for a rich grammar. A
/// grammar stays compiled between files, then is freed once unused this long.
const IDLE_RELEASE: Duration = Duration::from_secs(30);

/// The grammar packs, searched in order and never merged: linking them into one
/// set would load every grammar at once, while a pack loads a grammar on first use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pack {
    /// Syntect's own, searched first so that its grammars keep their colors where
    /// bat's pack has one too.
    Syntect,
    /// bat's, for the languages Syntect lacks.
    Bat,
}

const PACKS: [Pack; 2] = [Pack::Syntect, Pack::Bat];

impl Pack {
    fn load(self) -> SyntaxSet {
        match self {
            Self::Syntect => SyntaxSet::load_defaults_newlines(),
            Self::Bat => two_face::syntax::extra_newlines(),
        }
    }
}

/// One copy of each pack, in `PACKS` order, to find grammars.
type Packs = [Arc<SyntaxSet>; 2];

fn load_packs() -> Packs {
    crate::ui::memory_diagnostics::checkpoint("syntax-initialization-start");
    let packs = PACKS.map(|pack| Arc::new(pack.load()));
    crate::ui::memory_diagnostics::checkpoint("syntax-initialization-complete");
    packs
}

/// The grammar `lookup` finds in `pack`, with its index.
fn locate(
    packs: &Packs,
    pack: Pack,
    lookup: impl Fn(&SyntaxSet) -> Option<&SyntaxReference>,
) -> Option<(Pack, usize)> {
    let set = &packs[pack as usize];
    let syntax = lookup(set)?;
    let index = set
        .syntaxes()
        .iter()
        .position(|item| std::ptr::eq(item, syntax))?;
    Some((pack, index))
}

/// The first pack where `lookup` finds a grammar, with that grammar's index.
fn search(
    packs: &Packs,
    lookup: impl Fn(&SyntaxSet) -> Option<&SyntaxReference>,
) -> Option<(Pack, usize)> {
    PACKS
        .into_iter()
        .find_map(|pack| locate(packs, pack, &lookup))
}

fn find(packs: &Packs, path: &str, text: &str) -> Option<(Pack, usize)> {
    let path = std::path::Path::new(path);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    BAT_FIRST
        .iter()
        .any(|preferred| extension.eq_ignore_ascii_case(preferred))
        .then(|| {
            locate(packs, Pack::Bat, |set| {
                set.find_syntax_by_extension(extension)
            })
        })
        .flatten()
        .or_else(|| search(packs, |set| set.find_syntax_by_extension(name)))
        .or_else(|| {
            ALIASES
                .iter()
                .find(|(from, _)| extension.eq_ignore_ascii_case(from))
                .and_then(|(_, to)| search(packs, |set| set.find_syntax_by_token(to)))
        })
        .or_else(|| search(packs, |set| set.find_syntax_by_extension(extension)))
        .or_else(|| search(packs, |set| set.find_syntax_by_token(extension)))
        .or_else(|| {
            text.lines()
                .next()
                .filter(|line| line.len() <= MAX_LINE_BYTES)
                .and_then(|line| search(packs, |set| set.find_syntax_by_first_line(line)))
        })
}

/// A grammar and the pack copy holding its compiled regexes.
struct Grammar {
    set: Arc<SyntaxSet>,
    index: usize,
}

impl Grammar {
    fn syntax(&self) -> &SyntaxReference {
        &self.set.syntaxes()[self.index]
    }
}

struct Entry {
    pack: Pack,
    grammar: Arc<Grammar>,
    used: Instant,
}

/// Each grammar compiles in a pack copy of its own, so that it is freed alone
/// once unused, whatever the others do. The search packs serve the first
/// grammar of each pack: a copy costs at most 1.5 ms and 1.2 MiB.
struct Cache {
    /// The search packs and when a grammar was last looked up.
    packs: Option<(Packs, Instant)>,
    grammars: Vec<Entry>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    packs: None,
    grammars: Vec::new(),
});

fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn grammar(path: &str, text: &str) -> Option<Arc<Grammar>> {
    let mut cache = cache();
    let now = Instant::now();
    if cache.packs.is_none() && cache.grammars.is_empty() {
        release_when_idle();
    }
    let packs = match &mut cache.packs {
        Some((packs, searched)) => {
            *searched = now;
            packs.clone()
        }
        None => cache.packs.insert((load_packs(), now)).0.clone(),
    };
    let (pack, index) = find(&packs, path, text)?;
    // Colors nothing: no need to keep it.
    if packs[pack as usize].syntaxes()[index].name == "Plain Text" {
        return None;
    }
    let position = cache
        .grammars
        .iter()
        .position(|entry| entry.pack == pack && entry.grammar.index == index);
    let entry = match position {
        Some(position) => &mut cache.grammars[position],
        None => {
            let search = &packs[pack as usize];
            let set = if cache
                .grammars
                .iter()
                .any(|entry| Arc::ptr_eq(&entry.grammar.set, search))
            {
                Arc::new(pack.load())
            } else {
                search.clone()
            };
            cache.grammars.push(Entry {
                pack,
                grammar: Arc::new(Grammar { set, index }),
                used: now,
            });
            cache.grammars.last_mut().expect("grammar just added")
        }
    };
    entry.used = now;
    Some(entry.grammar.clone())
}

/// What `expire` took out of the cache, to drop once it is unlocked.
struct Released {
    grammars: Vec<Arc<Grammar>>,
    packs: Option<Packs>,
}

/// Takes out the grammars that no analysis holds and none asked for during
/// `IDLE_RELEASE`, then the search packs once unused as long, or at once if a
/// released grammar compiled in them. Returns how long until the next check,
/// or `None` once the cache is empty.
fn expire(cache: &mut Cache, now: Instant) -> (Released, Option<Duration>) {
    let idle = |used: Instant| now.saturating_duration_since(used) >= IDLE_RELEASE;
    let mut grammars = Vec::new();
    cache.grammars.retain(|entry| {
        let unused = idle(entry.used) && Arc::strong_count(&entry.grammar) == 1;
        if unused {
            grammars.push(entry.grammar.clone());
        }
        !unused
    });
    let packs = cache
        .packs
        .take_if(|(packs, searched)| {
            idle(*searched)
                || grammars
                    .iter()
                    .any(|grammar| packs.iter().any(|search| Arc::ptr_eq(search, &grammar.set)))
        })
        .map(|(packs, _)| packs);
    let next = cache
        .grammars
        .iter()
        .map(|entry| entry.used)
        .chain(cache.packs.as_ref().map(|(_, searched)| *searched))
        .min()
        .map(|used| {
            IDLE_RELEASE
                .saturating_sub(now.saturating_duration_since(used))
                .max(Duration::from_secs(1))
        });
    (Released { grammars, packs }, next)
}

/// Frees each grammar `IDLE_RELEASE` after its last use, while the cache holds
/// any. The next analysis loads it again in a few milliseconds and compiles it
/// anew.
fn release_when_idle() {
    let watcher = std::thread::Builder::new()
        .name("syntax-release".into())
        .spawn(|| loop {
            let (released, next) = expire(&mut cache(), Instant::now());
            if !released.grammars.is_empty() || released.packs.is_some() {
                drop(released);
                oxyde_lib::platform::platform().return_freed_memory();
                crate::ui::memory_diagnostics::checkpoint("syntax-released");
            }
            let Some(wait) = next else {
                return;
            };
            std::thread::sleep(wait);
        });
    if let Err(error) = watcher {
        log::warn!("Compiled syntaxes stay in memory: {error}");
    }
}

/// RGB values encode categories only; render resolves the current Oxyde theme on
/// every frame, so switching themes never requires another parse.
static THEME: LazyLock<Theme> = LazyLock::new(|| {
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
    theme
});

#[derive(Clone)]
pub(super) struct Span {
    pub(super) range: Range<usize>,
    pub(super) kind: u8,
}

/// Loads the search packs before the first file needs them.
#[cfg(all(test, target_os = "windows"))]
pub(super) fn warm() {
    grammar("warm.rs", "");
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
    let Some(grammar) = grammar(path, text) else {
        return;
    };
    let (set, syntax) = (&grammar.set, grammar.syntax());
    let mut highlighter = HighlightLines::new(syntax, &THEME);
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
