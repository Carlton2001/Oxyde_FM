//! A desktop entry that starts an application, and its `Exec` line as the Desktop Entry
//! specification reads it. Oxyde starts what it read and showed, never another reading.
use super::super::linux_templates::desktop_entries::{languages, unescape};
use crate::platform::{FileSlot, Launch};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;

/// What the entry of `text`, the file at `location`, starts and whether in a terminal.
/// None when it starts no application.
pub(super) fn read(text: &str, location: &Path) -> Option<(Launch, bool)> {
    let entry = keys(text)?;
    let value = |key: &str| {
        entry
            .get(key)
            .map(|value| value.as_str())
            .filter(|value| !value.is_empty())
    };
    let is_true = |key| is_true(&entry, key);
    if value("Type")?.trim_end() != "Application" || is_true("Hidden") {
        return None;
    }
    let languages = languages(|name| std::env::var(name).ok());
    let name = languages
        .iter()
        .find_map(|language| value(&format!("Name[{language}]")))
        .or_else(|| value("Name"))
        .unwrap_or_default();
    let (arguments, files) = match value("Exec") {
        Some(exec) => arguments(exec, name, value("Icon"), location)?,
        // Only the session bus can start it: the command that asks it to is shown and run.
        None => {
            let stem = location.file_stem()?.to_str()?;
            if !is_true("DBusActivatable") || !is_bus_name(stem) {
                return None;
            }
            let command = ["gapplication", "launch", stem].map(OsString::from);
            (command.into(), None)
        }
    };
    let launch = Launch {
        name: name.to_owned(),
        arguments,
        files,
        folder: value("Path").map(str::to_owned),
        try_exec: value("TryExec").map(str::to_owned),
    };
    Some((launch, is_true("Terminal")))
}

fn is_true(entry: &HashMap<&str, String>, key: &str) -> bool {
    matches!(
        entry.get(key).map(|value| value.trim_end()),
        Some("true" | "1")
    )
}

/// The web page or the mail recipient the entry of `text` links to. None for any other
/// address: a `file` one could lead to an entry that starts a program.
pub(super) fn link(text: &str) -> Option<String> {
    let entry = keys(text)?;
    if entry.get("Type")?.trim_end() != "Link" || is_true(&entry, "Hidden") {
        return None;
    }
    let address = match (entry.get("URL"), entry.get("URL[$e]")) {
        (Some(address), None) => address.clone(),
        (None, Some(address)) => without_variables(address)?,
        _ => return None,
    };
    let address = address.trim_end();
    let (scheme, rest) = address.split_once(':')?;
    let rest = if scheme.eq_ignore_ascii_case("mailto") {
        rest
    } else if ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web))
    {
        rest.strip_prefix("//")?
    } else {
        return None;
    };
    // Whole: KDE writes a space as it is; bytes outside UTF-8 were replaced.
    let unclear = |c: char| {
        c.is_control() || (c.is_whitespace() && c != ' ') || c == char::REPLACEMENT_CHARACTER
    };
    (!rest.is_empty() && !address.contains(unclear)).then(|| address.replace(' ', "%20"))
}

/// A value KDE wrote under a `[$e]` key, where `$$` stands for `$`. None where KDE would
/// put a variable or the output of a command.
fn without_variables(value: &str) -> Option<String> {
    let parts: Vec<_> = value.split("$$").collect();
    (!parts.iter().any(|part| part.contains('$'))).then(|| parts.join("$"))
}

/// The keys of the `[Desktop Entry]` group. None for what readers disagree about: a group
/// or a key written twice, or a line that is none of these.
fn keys(text: &str) -> Option<HashMap<&str, String>> {
    let mut entry = HashMap::new();
    let mut groups = HashSet::new();
    let mut seen = HashSet::new();
    let mut group = None;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = line.trim_start_matches([' ', '\t']);
        if line.is_empty() || line.starts_with('#') {
        } else if line.starts_with('[') {
            let name = line.trim_end().strip_prefix('[')?.strip_suffix(']')?;
            if !groups.insert(name) {
                return None;
            }
            group = Some(name);
            seen.clear();
        } else {
            let (key, value) = line.split_once('=')?;
            let key = key.trim_end();
            let group = group?;
            if !seen.insert(key) {
                return None;
            }
            if group == "Desktop Entry" {
                entry.insert(key, unescape(value.trim_start()));
            }
        }
    }
    Some(entry)
}

fn is_bus_name(name: &str) -> bool {
    name.len() <= 255
        && name.contains('.')
        && name.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with(|c: char| c.is_ascii_digit())
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// The program and arguments of `exec`, opening no file, for the entry of that `name` and
/// `icon` at `location`, and where its files go. None when the line does not parse.
pub(super) fn arguments(
    exec: &str,
    name: &str,
    icon: Option<&str>,
    location: &Path,
) -> Option<(Vec<OsString>, Option<FileSlot>)> {
    let mut arguments = Vec::new();
    let mut files = None;
    for word in split(exec)? {
        if word == "%i" {
            if let Some(icon) = icon {
                arguments.push("--icon".into());
                arguments.push(icon.into());
            }
            continue;
        }
        let mut expanded = OsString::new();
        let mut code = false;
        // What comes before a file code in this word, and the code.
        let mut file = None;
        let mut chars = word.chars();
        let mut plain = [0; 4];
        while let Some(c) = chars.next() {
            if c != '%' {
                expanded.push(c.encode_utf8(&mut plain));
                continue;
            }
            match chars.next()? {
                '%' => expanded.push("%"),
                'c' => expanded.push(name),
                'k' => expanded.push(location),
                // The first file code takes the files; the specification allows one.
                found @ ('f' | 'F' | 'u' | 'U') => {
                    code = true;
                    if files.is_none() && file.is_none() {
                        file = Some((std::mem::take(&mut expanded), found));
                    }
                }
                // No file is given; unknown and deprecated codes are removed, as GLib does.
                _ => code = true,
            }
        }
        let slot = file.map(|(before, code)| {
            let after = expanded.clone();
            expanded = before.clone();
            expanded.push(&after);
            (before, after, code)
        });
        let at = arguments.len();
        // An argument made of a code with nothing to stand for goes away.
        let kept = !(code && expanded.is_empty());
        if kept {
            arguments.push(expanded);
        }
        if let Some((before, after, code)) = slot {
            let all = matches!(code, 'F' | 'U');
            // Nothing takes the place of the program, and a list is an argument of its own.
            if at > 0 && (!all || !kept) {
                files = Some(FileSlot {
                    at,
                    all,
                    replaces: kept,
                    before,
                    after,
                    code,
                });
            }
        }
    }
    (!arguments.is_empty()).then_some((arguments, files))
}

/// Splits `line` into words as GLib's shell parser does, which the specification's double
/// quotes are part of. None for a quote left open.
pub(super) fn split(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => words.extend(word.take()),
            '\\' => word.get_or_insert_default().push(chars.next()?),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '`' | '$' | '\\') => word.push(c),
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}
