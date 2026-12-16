//! Grammar lookup and the cache that compiles each grammar alone and frees it
//! once idle.
use crate::MAX_LINE_BYTES;
use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};
use syntect::parsing::{SyntaxReference, SyntaxSet};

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
/// grammar stays compiled between texts, then is freed once unused this long.
pub(crate) const IDLE_RELEASE: Duration = Duration::from_secs(30);

/// What the engine reports to the application, which may measure memory or
/// hand freed pages back to the system.
#[derive(Debug)]
pub enum Event<'a> {
    /// The search packs start loading.
    PacksLoading,
    /// The search packs are loaded.
    PacksLoaded,
    /// Idle grammars or packs were just freed, on the release thread.
    Released,
    /// The release thread did not start: compiled grammars stay until exit.
    NoRelease(&'a std::io::Error),
}

static OBSERVER: OnceLock<fn(Event)> = OnceLock::new();

/// Sends the engine's events to `observer`. Only the first observer is kept;
/// returns false when one was already set.
pub fn observe(observer: fn(Event)) -> bool {
    OBSERVER.set(observer).is_ok()
}

fn notify(event: Event) {
    if let Some(observer) = OBSERVER.get() {
        observer(event);
    }
}

/// The grammar packs, searched in order and never merged: linking them into one
/// set would load every grammar at once, while a pack loads a grammar on first use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pack {
    /// Syntect's own, searched first so that its grammars keep their colors where
    /// bat's pack has one too.
    Syntect,
    /// bat's, for the languages Syntect lacks.
    Bat,
}

pub(crate) const PACKS: [Pack; 2] = [Pack::Syntect, Pack::Bat];

impl Pack {
    pub(crate) fn load(self) -> SyntaxSet {
        match self {
            Self::Syntect => SyntaxSet::load_defaults_newlines(),
            Self::Bat => two_face::syntax::extra_newlines(),
        }
    }
}

/// One copy of each pack, in `PACKS` order, to find grammars.
pub(crate) type Packs = [Arc<SyntaxSet>; 2];

pub(crate) fn load_packs() -> Packs {
    notify(Event::PacksLoading);
    let packs = PACKS.map(|pack| Arc::new(pack.load()));
    notify(Event::PacksLoaded);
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

pub(crate) fn find(packs: &Packs, path: &str, text: &str) -> Option<(Pack, usize)> {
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

/// A grammar and the pack copy holding its compiled regexes. Holding it keeps
/// it compiled.
pub struct Grammar {
    pub(crate) set: Arc<SyntaxSet>,
    pub(crate) index: usize,
}

impl Grammar {
    pub(crate) fn syntax(&self) -> &SyntaxReference {
        &self.set.syntaxes()[self.index]
    }

    /// The grammar's name, such as `Rust` or `Markdown`.
    pub fn name(&self) -> &str {
        &self.syntax().name
    }
}

pub(crate) struct Entry {
    pub(crate) pack: Pack,
    pub(crate) grammar: Arc<Grammar>,
    pub(crate) used: Instant,
}

/// Each grammar compiles in a pack copy of its own, so that it is freed alone
/// once unused, whatever the others do. The search packs serve the first
/// grammar of each pack: a copy costs at most 1.5 ms and 1.2 MiB.
pub(crate) struct Cache {
    /// The search packs and when a grammar was last looked up.
    pub(crate) packs: Option<(Packs, Instant)>,
    pub(crate) grammars: Vec<Entry>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    packs: None,
    grammars: Vec::new(),
});

fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The grammar of `path`: by its extension, its file name or a code block
/// language written as `block.<language>`, then by the first line of `text`
/// (a shebang). None for unknown or plain text.
pub fn grammar(path: &str, text: &str) -> Option<Arc<Grammar>> {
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
pub(crate) struct Released {
    pub(crate) grammars: Vec<Arc<Grammar>>,
    pub(crate) packs: Option<Packs>,
}

/// Takes out the grammars that no analysis holds and none asked for during
/// `IDLE_RELEASE`, then the search packs once unused as long, or at once if a
/// released grammar compiled in them. Returns how long until the next check,
/// or `None` once the cache is empty.
pub(crate) fn expire(cache: &mut Cache, now: Instant) -> (Released, Option<Duration>) {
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
        .spawn(|| {
            loop {
                let (released, next) = expire(&mut cache(), Instant::now());
                if !released.grammars.is_empty() || released.packs.is_some() {
                    drop(released);
                    notify(Event::Released);
                }
                let Some(wait) = next else {
                    return;
                };
                std::thread::sleep(wait);
            }
        });
    if let Err(error) = watcher {
        notify(Event::NoRelease(&error));
    }
}
