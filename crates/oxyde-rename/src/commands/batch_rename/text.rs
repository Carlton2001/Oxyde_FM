//! Transformations of a name that need no data from the file.
use super::Numbers;
use oxyde_core::utils::char_is_mark;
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
            // Nor does an accent that is a character of its own, as macOS writes them.
            inside = word || inside && (matches!(character, '\'' | '’') || char_is_mark(character));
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
    let mut plain = String::with_capacity(joined.len());
    for character in joined.chars() {
        match latin(character) {
            Some(letters) => plain.push_str(letters),
            None => plain.push(character),
        }
    }
    // Only Latin, Greek and Cyrillic marks: other scripts change letters with theirs.
    plain
        .nfd()
        .filter(|character| !matches!(character, '\u{300}'..='\u{36f}'))
        .nfc()
        .collect()
}

/// Latin letters that carry their mark inside, which decomposing does not take off.
fn latin(character: char) -> Option<&'static str> {
    Some(match character {
        'ø' => "o",
        'Ø' => "O",
        'ł' => "l",
        'Ł' => "L",
        'đ' | 'ð' => "d",
        'Đ' | 'Ð' => "D",
        'ħ' => "h",
        'Ħ' => "H",
        'ŧ' => "t",
        'Ŧ' => "T",
        'ı' => "i",
        'ŀ' => "l",
        'Ŀ' => "L",
        'ſ' => "s",
        'ƒ' => "f",
        'ĸ' => "k",
        'œ' => "oe",
        'Œ' => "OE",
        'æ' => "ae",
        'Æ' => "AE",
        'ß' => "ss",
        'ẞ' => "SS",
        'þ' => "th",
        'Þ' => "TH",
        _ => return None,
    })
}

/// Each run of ASCII digits chosen, with leading zeros up to `width` digits.
pub(super) fn pad_numbers(text: &str, width: usize, which: Numbers) -> String {
    let runs: Vec<(usize, usize)> = {
        let mut runs = Vec::new();
        let mut start = None;
        for (index, byte) in text.bytes().enumerate().chain([(text.len(), b' ')]) {
            match (byte.is_ascii_digit(), start) {
                (true, None) => start = Some(index),
                (false, Some(from)) => {
                    runs.push((from, index));
                    start = None;
                }
                _ => {}
            }
        }
        runs
    };
    let chosen = match which {
        Numbers::All => &runs[..],
        Numbers::First => &runs[..runs.len().min(1)],
        Numbers::Last => &runs[runs.len().saturating_sub(1)..],
    };
    let mut out = String::with_capacity(text.len() + width);
    let mut end = 0;
    for &(from, to) in chosen {
        out.push_str(&text[end..from]);
        out.extend(std::iter::repeat_n('0', width.saturating_sub(to - from)));
        out.push_str(&text[from..to]);
        end = to;
    }
    out.push_str(&text[end..]);
    out
}
