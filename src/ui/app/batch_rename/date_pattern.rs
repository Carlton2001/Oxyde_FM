//! A custom date format as the user types it, with the letters of their language
//! (AAAA-MM-JJ in French), and as a recipe keeps it, the same in every language
//! (`%Y-%m-%d`, read by `DateFormat::custom`).
use crate::ui::i18n::Language;

/// What each code of a kept pattern is typed as, the longest first where one holds another.
fn letters(language: Language) -> [(&'static str, &'static str); 7] {
    let (year, short, day) = match language {
        Language::French => ("AAAA", "AA", "JJ"),
        Language::English => ("YYYY", "YY", "DD"),
        Language::German => ("JJJJ", "JJ", "TT"),
        Language::Spanish => ("AAAA", "AA", "DD"),
        Language::Italian => ("AAAA", "AA", "GG"),
    };
    [
        (year, "%Y"),
        (short, "%y"),
        ("MM", "%m"),
        (day, "%d"),
        ("hh", "%H"),
        ("mm", "%M"),
        ("ss", "%S"),
    ]
}

/// The pattern typed in `language`, as a recipe keeps it.
pub(super) fn kept(typed: &str, language: Language) -> String {
    let letters = letters(language);
    let mut kept = String::with_capacity(typed.len() + 8);
    let mut rest = typed;
    'next: while let Some(char) = rest.chars().next() {
        for (typed, code) in letters {
            if let Some(after) = rest.strip_prefix(typed) {
                kept.push_str(code);
                rest = after;
                continue 'next;
            }
        }
        if char == '%' {
            kept.push('%');
        }
        kept.push(char);
        rest = &rest[char.len_utf8()..];
    }
    kept
}

/// A kept pattern with the letters of `language`; codes it does not know stay as they are.
pub(super) fn typed(kept: &str, language: Language) -> String {
    let letters = letters(language);
    let mut typed = String::with_capacity(kept.len() + 8);
    let mut chars = kept.chars().peekable();
    while let Some(char) = chars.next() {
        if char != '%' {
            typed.push(char);
            continue;
        }
        let code = chars.peek().copied();
        let found = letters
            .iter()
            .find(|(_, known)| code.is_some_and(|code| known.ends_with(code)));
        match (code, found) {
            (Some('%'), _) => typed.push('%'),
            (Some(_), Some((letters, _))) => typed.push_str(letters),
            (Some(other), None) => {
                typed.push('%');
                typed.push(other);
            }
            (None, _) => {
                typed.push('%');
                continue;
            }
        }
        chars.next();
    }
    typed
}

#[cfg(test)]
#[path = "tests/date_pattern.rs"]
mod tests;
