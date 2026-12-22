//! What changes between two names, word by word.
use super::template::changed;
use std::ops::Range;

/// The places of the parts that leave the old name, and of those that enter the new one.
pub(super) type Differences = (Vec<Range<usize>>, Vec<Range<usize>>);

/// Runs of letters and of digits, and every other character alone.
fn words(name: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (index, character) in name.char_indices() {
        let kind = match character {
            _ if character.is_alphabetic() => Some(true),
            _ if character.is_numeric() => Some(false),
            _ => None,
        };
        let end = index + character.len_utf8();
        match words.last_mut() {
            Some(word) if kind.is_some() && kind == last => word.end = end,
            _ => words.push(index..end),
        }
        last = kind;
    }
    words
}

pub(super) fn differences(old: &str, new: &str) -> Differences {
    if old == new {
        return Differences::default();
    }
    let (left, right) = (words(old), words(new));
    let same = |i: usize, j: usize| old[left[i].clone()] == new[right[j].clone()];
    // The length of the longest common text after each pair of words.
    let width = right.len() + 1;
    let mut common = vec![0usize; (left.len() + 1) * width];
    for i in (0..left.len()).rev() {
        for j in (0..right.len()).rev() {
            common[i * width + j] = if same(i, j) {
                common[(i + 1) * width + j + 1] + left[i].len()
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let (mut from, mut to) = (0, 0);
    let mut hunks: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut add = |gone: Range<usize>, come: Range<usize>| {
        if gone.is_empty() && come.is_empty() {
            return;
        }
        match hunks.last_mut() {
            // A lone separator between two changes would only cut them in pieces.
            Some((before, after))
                if !old[before.end..gone.start]
                    .chars()
                    .any(char::is_alphanumeric) =>
            {
                before.end = gone.end;
                after.end = come.end;
            }
            _ => hunks.push((gone, come)),
        }
    };
    while i < left.len() && j < right.len() {
        if same(i, j) {
            add(from..left[i].start, to..right[j].start);
            (from, to) = (left[i].end, right[j].end);
            (i, j) = (i + 1, j + 1);
        } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    add(from..old.len(), to..new.len());
    let mut found = Differences::default();
    for (gone, come) in hunks {
        // A word that only grew or shrank shows that much.
        let (out, into) = changed(&old[gone.clone()], &new[come.clone()]);
        if !out.is_empty() {
            found.0.push(gone.start + out.start..gone.start + out.end);
        }
        if !into.is_empty() {
            found.1.push(come.start + into.start..come.start + into.end);
        }
    }
    found
}

#[cfg(test)]
#[path = "tests/differences.rs"]
mod tests;
