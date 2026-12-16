//! The places a tab went through, the nearest last in each direction.

use crate::ui::paths::paths_match;

/// Places kept per direction of a tab's history: the nearest ones.
const MAX_PLACES: usize = 50;

/// Adds `path` as the nearest place of `stack`, dropping the farthest past the limit.
pub(crate) fn remember_place(stack: &mut Vec<String>, path: String) {
    stack.push(path);
    keep_nearest(stack);
}

/// Drops the farthest places of `stack` past the limit.
pub(super) fn keep_nearest(stack: &mut Vec<String>) {
    stack.drain(..stack.len().saturating_sub(MAX_PLACES));
}

/// The `limit` nearest places of `stack`, each once at its nearest passage and without
/// `current`, with the steps that lead there.
pub(crate) fn distinct_places<'a>(
    stack: &'a [String],
    current: &str,
    limit: usize,
) -> Vec<(usize, &'a str)> {
    let mut places: Vec<(usize, &str)> = Vec::new();
    for (index, path) in stack.iter().rev().enumerate() {
        if places.len() == limit {
            break;
        }
        if !paths_match(path, current) && !places.iter().any(|(_, seen)| paths_match(path, seen)) {
            places.push((index + 1, path));
        }
    }
    places
}

#[cfg(test)]
#[path = "tests/history.rs"]
mod tests;
