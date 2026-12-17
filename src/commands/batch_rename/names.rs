//! Name pieces and the rules a proposed name must follow before any disk check.
use super::Problem;
use std::borrow::Cow;

/// The name and its extension, without the dot between them.
pub(super) fn split(name: &str, directory: bool, compound: bool) -> (&str, &str) {
    if !directory {
        if compound {
            if let Some((stem, extension)) = crate::utils::archive::split_compound_tar_suffix(name)
            {
                if !stem.is_empty() {
                    return (stem, extension);
                }
            }
        }
        if let Some((stem, extension)) = name.rsplit_once('.') {
            if !stem.is_empty() && !extension.is_empty() {
                return (stem, extension);
            }
        }
    }
    (name, "")
}

/// Whether the two names of a file end in different formats.
pub fn changes_extension(before: &str, after: &str) -> bool {
    !split(before, false, true)
        .1
        .eq_ignore_ascii_case(split(after, false, true).1)
}

fn forbidden(character: char, windows: bool) -> bool {
    matches!(character, '/' | '\0')
        || windows
            && (character.is_control()
                || matches!(character, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// A tag's text as part of a name: what a name cannot hold becomes a dash.
pub(super) fn adapt(value: &str, windows: bool) -> Cow<'_, str> {
    let value = value.trim();
    if value.contains(|character| forbidden(character, windows)) {
        Cow::Owned(value.replace(|character| forbidden(character, windows), "-"))
    } else {
        Cow::Borrowed(value)
    }
}

/// What every folder refuses; the folder's own rules are checked on disk.
pub fn check_name(name: &str, windows: bool) -> Result<(), Problem> {
    let windows = windows || cfg!(windows);
    if matches!(name, "" | "." | "..")
        || name.contains(|character| forbidden(character, windows))
        || windows && (name.ends_with(['.', ' ']) || reserved(name))
    {
        return Err(Problem::InvalidName);
    }
    let length = if cfg!(windows) {
        name.encode_utf16().count()
    } else {
        name.len()
    };
    if length > 255 {
        return Err(Problem::TooLong);
    }
    Ok(())
}

/// Device names Windows keeps for itself, whatever their extension.
fn reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|port| {
        base.strip_prefix(port).is_some_and(|number| {
            let mut characters = number.chars();
            matches!(characters.next(), Some('0'..='9' | '¹' | '²' | '³'))
                && characters.next().is_none()
        })
    })
}
