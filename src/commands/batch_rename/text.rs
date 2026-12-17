//! Transformations of a name that need no data from the file.
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Byte index of the grapheme `count`, or the end of a shorter text.
pub(super) fn grapheme_index(text: &str, count: u32) -> usize {
    text.grapheme_indices(true)
        .nth(count as usize)
        .map_or(text.len(), |(index, _)| index)
}

pub(super) fn remove_last(text: &str, count: u32) -> &str {
    let Some(last) = (count as usize).checked_sub(1) else {
        return text;
    };
    let end = text
        .grapheme_indices(true)
        .rev()
        .nth(last)
        .map_or(0, |(index, _)| index);
    &text[..end]
}

/// Each word with a capital, the rest in lowercase. An apostrophe stays in its word.
pub(super) fn title_case(text: &str) -> String {
    let mut inside = false;
    text.chars()
        .flat_map(|character| {
            let word = character.is_alphanumeric();
            let first = word && !inside;
            inside = word || inside && matches!(character, '\'' | '’');
            cased(character, first)
        })
        .collect()
}

/// A capital on the first letter only.
pub(super) fn sentence_case(text: &str) -> String {
    let mut started = false;
    text.chars()
        .flat_map(|character| {
            let first = !started && character.is_alphanumeric();
            started |= first;
            cased(character, first)
        })
        .collect()
}

fn cased(character: char, upper: bool) -> Vec<char> {
    if upper {
        character.to_uppercase().collect()
    } else {
        character.to_lowercase().collect()
    }
}

/// Trims, joins repeated spaces and, when asked, opens separators and drops accents.
pub(super) fn clean(text: &str, separators: bool, accents: bool) -> String {
    let spaced = if separators {
        text.replace(['_', '.'], " ")
    } else {
        text.to_owned()
    };
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if !accents {
        return joined;
    }
    // Only Latin, Greek and Cyrillic marks: other scripts change letters with theirs.
    joined
        .nfd()
        .filter(|character| !matches!(character, '\u{300}'..='\u{36f}'))
        .nfc()
        .collect()
}
