//! Name pieces and the rules a proposed name must follow before any disk check.
use super::{Problem, Scope};
use std::borrow::Cow;

/// The name and its extension, without the dot between them.
pub(super) fn split(name: &str, directory: bool, compound: bool) -> (&str, &str) {
    if !directory {
        if compound {
            if let Some((stem, extension)) =
                oxyde_core::utils::archive::split_compound_tar_suffix(name)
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

/// A name as the batch's scope cuts it, while its rules change it. A rule working on the
/// batch's own part changes that part alone, as a stem holding dots or left empty; a rule
/// of another scope sees the whole name cut its own way, which is then cut again.
pub(super) struct Cut {
    stem: String,
    extension: String,
    directory: bool,
    compound: bool,
}

impl Cut {
    pub(super) fn new(name: &str, directory: bool, scope: Scope) -> Self {
        let compound = scope != Scope::LastStem;
        let (stem, extension) = split(name, directory, compound);
        Self {
            stem: stem.to_owned(),
            extension: extension.to_owned(),
            directory,
            compound,
        }
    }

    fn whole(&self) -> String {
        join(&self.stem, &self.extension)
    }

    /// Whether `scope` cuts the name as the batch does.
    fn own(&self, scope: Scope) -> bool {
        (scope != Scope::LastStem) == self.compound
    }

    /// The part a rule of `scope` works on; `None` for the extension of a name without one.
    pub(super) fn part(&self, scope: Scope) -> Option<String> {
        let part = match scope {
            Scope::Full => return Some(self.whole()),
            Scope::Stem | Scope::LastStem if self.own(scope) => return Some(self.stem.clone()),
            Scope::Extension if self.own(scope) => self.extension.clone(),
            _ => {
                let whole = self.whole();
                let (stem, extension) = split(&whole, self.directory, scope != Scope::LastStem);
                match scope {
                    Scope::Extension => extension.to_owned(),
                    _ => return Some(stem.to_owned()),
                }
            }
        };
        (!part.is_empty()).then_some(part)
    }

    /// Puts back the part a rule of `scope` wrote.
    pub(super) fn set(&mut self, scope: Scope, part: String) {
        let whole = match scope {
            Scope::Stem | Scope::LastStem if self.own(scope) => return self.stem = part,
            Scope::Extension if self.own(scope) => return self.extension = part,
            Scope::Full => part,
            _ => {
                let whole = self.whole();
                let (stem, extension) = split(&whole, self.directory, scope != Scope::LastStem);
                match scope {
                    Scope::Extension => join(stem, &part),
                    _ => join(&part, extension),
                }
            }
        };
        let (stem, extension) = split(&whole, self.directory, self.compound);
        self.stem = stem.to_owned();
        self.extension = extension.to_owned();
    }

    /// The new name. An emptied stem empties it: it must not leave its extension as a
    /// hidden file. An emptied extension leaves the stem alone.
    pub(super) fn name(self) -> String {
        if self.stem.is_empty() {
            String::new()
        } else {
            self.whole()
        }
    }
}

fn join(stem: &str, extension: &str) -> String {
    if extension.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}.{extension}")
    }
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
