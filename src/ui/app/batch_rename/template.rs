//! A rule's template as one line of text: what the user types, with a `‹name›` for each
//! value read from the file. A name keeps its options while the text around it changes,
//! and goes away whole.
use oxyde_lib::commands::batch_rename::Part;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

const OPEN: char = '‹';
const CLOSE: char = '›';

/// Names in the interface's language, both ways.
pub(super) trait Names {
    /// `None` for what is written as text.
    fn name(&self, part: &Part) -> Option<String>;
    /// The value a name stands for, with its default options.
    fn part(&self, name: &str) -> Option<Part>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Template {
    text: String,
    tokens: Vec<(Range<usize>, Part)>,
    /// `$1` and `${name}` are captures, and `$$` a dollar.
    captures: bool,
    /// The value the last edit put in, by its place.
    inserted: Option<usize>,
}

static CAPTURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$(?:(\$)|([0-9]+)|\{([a-zA-Z_][a-zA-Z0-9_]*)\})").expect("a constant pattern")
});

pub(super) fn token(name: &str) -> String {
    format!("{OPEN}{name}{CLOSE}")
}

/// Parts as they read in the field; also the summary of a closed rule.
pub(super) fn display(parts: &[Part], captures: bool, names: &dyn Names) -> String {
    Template::new(parts, captures, names).text
}

impl Template {
    pub(super) fn new(parts: &[Part], captures: bool, names: &dyn Names) -> Self {
        let mut template = Self {
            captures,
            ..Self::default()
        };
        for part in parts {
            let start = template.text.len();
            match part {
                Part::Text(text) if captures => {
                    template.text.push_str(&text.replace('$', "$$"));
                }
                Part::Text(text) => template.text.push_str(text),
                Part::Capture(key) if key.bytes().all(|byte| byte.is_ascii_digit()) => {
                    template.text.push_str(&format!("${key}"));
                }
                Part::Capture(key) => template.text.push_str(&format!("${{{key}}}")),
                _ => {
                    let Some(name) = names.name(part) else {
                        continue;
                    };
                    template.text.push_str(&token(&name));
                    let range = start..template.text.len();
                    template.tokens.push((range, part.clone()));
                }
            }
        }
        template
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// The values, in their order in the text.
    pub(super) fn values(&self) -> impl Iterator<Item = &Part> {
        self.tokens.iter().map(|(_, part)| part)
    }

    pub(super) fn value_mut(&mut self, index: usize) -> Option<&mut Part> {
        self.tokens.get_mut(index).map(|(_, part)| part)
    }

    pub(super) fn inserted(&self) -> Option<usize> {
        self.inserted
    }

    /// The same text, its dollars read otherwise.
    pub(super) fn set_captures(&mut self, captures: bool) {
        self.captures = captures;
    }

    pub(super) fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut start = 0;
        for (range, part) in &self.tokens {
            self.push_text(&self.text[start..range.start], &mut parts);
            parts.push(part.clone());
            start = range.end;
        }
        self.push_text(&self.text[start..], &mut parts);
        parts
    }

    fn push_text(&self, text: &str, parts: &mut Vec<Part>) {
        let mut literal = String::new();
        let mut start = 0;
        if self.captures {
            for found in CAPTURE.captures_iter(text) {
                let Some(whole) = found.get(0) else {
                    continue;
                };
                literal.push_str(&text[start..whole.start()]);
                start = whole.end();
                match found.get(2).or_else(|| found.get(3)) {
                    Some(key) => {
                        if !literal.is_empty() {
                            parts.push(Part::Text(std::mem::take(&mut literal)));
                        }
                        parts.push(Part::Capture(key.as_str().to_owned()));
                    }
                    None => literal.push('$'),
                }
            }
        }
        literal.push_str(&text[start..]);
        if !literal.is_empty() {
            parts.push(Part::Text(literal));
        }
    }

    /// A text put in or taken out beside a similar one has several possible places, such as
    /// `‹Artist›` before `‹Album›`: prefers the one that cuts no name.
    fn spare_names(&self, old: &mut Range<usize>, inserted: &mut String) {
        let cuts = |old: &Range<usize>| {
            let mut names = self.tokens.iter().map(|(range, _)| range);
            names.any(|name| {
                let starts = name.start < old.start && old.start < name.end;
                starts || (name.start < old.end && old.end < name.end)
            })
        };
        let (mut place, mut moved) = (old.clone(), inserted.clone());
        while cuts(&place) {
            // The same text one character earlier, if it reads the same there.
            let Some(before) = self.text[..place.start].chars().next_back() else {
                return;
            };
            let length = before.len_utf8();
            if place.is_empty() && moved.ends_with(before) {
                moved.truncate(moved.len() - length);
                moved.insert(0, before);
            } else if !moved.is_empty() || !self.text[place.clone()].ends_with(before) {
                return;
            }
            place = place.start - length..place.end - length;
        }
        (*old, *inserted) = (place, moved);
    }

    /// Follows an edit of the field. The text to show instead, with its caret, comes back
    /// when the edit cut into a name: the name goes whole, and what was typed stays.
    pub(super) fn edit(&mut self, text: &str, names: &dyn Names) -> Option<(String, usize)> {
        if text == self.text {
            return None;
        }
        let (mut old, inserted) = changed(&self.text, text);
        let mut inserted = text[inserted].to_owned();
        self.spare_names(&mut old, &mut inserted);
        for (range, _) in &self.tokens {
            let inside = old.start > range.start && old.start < range.end;
            if old.is_empty() {
                // Typing inside a name writes after it.
                if inside {
                    old = range.end..range.end;
                }
            } else if old.start < range.end && old.end > range.start {
                old = old.start.min(range.start)..old.end.max(range.end);
            }
        }
        let (kept, mut replaced): (Vec<_>, Vec<_>) = std::mem::take(&mut self.tokens)
            .into_iter()
            .partition(|(range, _)| range.end <= old.start || range.start >= old.end);
        let (mut tokens, after): (Vec<_>, Vec<_>) = kept
            .into_iter()
            .partition(|(range, _)| range.end <= old.start);
        let known = tokens.len();
        for (range, part) in pasted(&inserted, old.start, names) {
            // A name the edit puts back, as undoing does, is the same value.
            let name = &inserted[range.start - old.start..range.end - old.start];
            let same = replaced
                .iter()
                .position(|(range, _)| &self.text[range.clone()] == name);
            let part = same.map_or(part, |index| replaced.remove(index).1);
            tokens.push((range, part));
        }
        self.inserted = (tokens.len() > known).then(|| tokens.len() - 1);
        let caret = old.start + inserted.len();
        tokens.extend(after.into_iter().map(|(range, part)| {
            let start = range.start - old.end + caret;
            (start..start + range.len(), part)
        }));
        self.tokens = tokens;
        self.text.replace_range(old, &inserted);
        (self.text != text).then(|| (self.text.clone(), caret))
    }
}

/// What differs between two texts: its place in `old`, and in `new`.
pub(super) fn changed(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let start = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, left), right)| left != right)
        .map_or(old.len().min(new.len()), |((index, _), _)| index);
    let end: usize = old[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(left, right)| left == right)
        .map(|(character, _)| character.len_utf8())
        .sum();
    (start..old.len() - end, start..new.len() - end)
}

/// The names in a text typed or pasted at `offset`.
fn pasted(text: &str, offset: usize, names: &dyn Names) -> Vec<(Range<usize>, Part)> {
    let mut found = Vec::new();
    let mut search = 0;
    while let Some(open) = text[search..].find(OPEN) {
        let start = search + open;
        let name = start + OPEN.len_utf8();
        let Some(length) = text[name..].find(CLOSE) else {
            break;
        };
        let end = name + length + CLOSE.len_utf8();
        if let Some(part) = names.part(&text[name..name + length]) {
            found.push((offset + start..offset + end, part));
            search = end;
        } else {
            search = name;
        }
    }
    found
}

#[cfg(test)]
#[path = "tests/template.rs"]
mod tests;
