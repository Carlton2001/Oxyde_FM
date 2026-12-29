//! KDE's templates, which Dolphin lists under Create New: `.desktop` files in the
//! `templates` folder of each XDG data folder, `Type=Link` with a `URL` naming the
//! file to copy. A user's file hides the system's of the same name.

use super::DocumentTemplate;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Kept by KDE's menu, offered by Oxyde's own items: New folder, Empty file.
const OWN_ITEMS: [&str; 2] = ["Directory.desktop", "EmptyFile.desktop"];
/// Read at most from one `.desktop` file.
const MAX_ENTRY_BYTES: u64 = 64 * 1024;

pub(super) fn on_kde(current_desktop: &str) -> bool {
    current_desktop
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("KDE"))
}

/// The XDG data folders, the user's first.
pub(super) fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(
            system
                .split(':')
                .map(PathBuf::from)
                .filter(|path| path.is_absolute()),
        )
        .collect()
}

/// The locales to look `Name[…]` up with, best first, as the Desktop Entry
/// specification and GLib derive them from `LANGUAGE` and `LC_MESSAGES`.
pub(in crate::platform) fn languages(variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut locales: Vec<String> = variable("LANGUAGE")
        .map(|list| list.split(':').map(str::to_owned).collect())
        .unwrap_or_default();
    if let Some(locale) = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| variable(name).filter(|value| !value.is_empty()))
    {
        locales.push(locale);
    }
    let mut languages = Vec::new();
    for locale in locales {
        let (locale, modifier) = match locale.split_once('@') {
            Some((locale, modifier)) => (locale.to_owned(), Some(modifier.to_owned())),
            None => (locale, None),
        };
        let locale = locale.split('.').next().unwrap_or_default();
        if locale.is_empty() || locale == "C" || locale == "POSIX" {
            continue;
        }
        let language = locale.split('_').next().unwrap_or_default();
        let mut variants = Vec::new();
        if let Some(modifier) = &modifier {
            variants.push(format!("{locale}@{modifier}"));
        }
        variants.push(locale.to_owned());
        if let Some(modifier) = &modifier {
            variants.push(format!("{language}@{modifier}"));
        }
        variants.push(language.to_owned());
        for variant in variants {
            if !languages.contains(&variant) {
                languages.push(variant);
            }
        }
    }
    languages
}

pub(super) fn templates(data_dirs: &[PathBuf], languages: &[String]) -> Vec<DocumentTemplate> {
    let mut seen = HashSet::new();
    let mut templates = Vec::new();
    for data in data_dirs {
        let folder = data.join("templates");
        let Ok(read) = fs::read_dir(&folder) else {
            continue;
        };
        let mut names: Vec<String> = read
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".desktop") && !name.starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            // Hidden or not, the first file of a name decides.
            if !seen.insert(name.clone()) || OWN_ITEMS.contains(&name.as_str()) {
                continue;
            }
            if let Some(template) = template(&folder, &name, languages) {
                templates.push(template);
            }
        }
    }
    templates.sort_by(|left, right| super::compare_labels(label(left), label(right)));
    templates.truncate(super::MAX_ENTRIES);
    templates
}

fn label(template: &DocumentTemplate) -> &str {
    match template {
        DocumentTemplate::File { label, .. } | DocumentTemplate::Folder { label, .. } => label,
    }
}

fn template(folder: &Path, name: &str, languages: &[String]) -> Option<DocumentTemplate> {
    let file = crate::utils::open_regular::open_regular(&folder.join(name)).ok()?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_ENTRY_BYTES), &mut text)
        .ok()?;
    let entry = Entry::parse(&text);
    if entry.get("Type")? != "Link"
        || entry.get("Hidden") == Some("true")
        || entry.get("NoDisplay") == Some("true")
    {
        return None;
    }
    let path = source(folder, entry.get("URL")?)?;
    // Links and applications, whose sources are `.desktop` files, need a dialog of their own.
    if path
        .extension()
        .is_some_and(|extension| extension == "desktop")
        || !fs::metadata(&path).is_ok_and(|metadata| metadata.is_file())
        || rustix::fs::access(&path, rustix::fs::Access::READ_OK).is_err()
    {
        return None;
    }
    let source_name = path.file_name()?.to_string_lossy().into_owned();
    // As KDE: everything after the source's first dot.
    let suffix = source_name
        .split_once('.')
        .map(|(_, suffix)| suffix)
        .filter(|suffix| !suffix.is_empty());
    let label = entry
        .localized("Name", languages)
        .map(strip_ellipsis)
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| source_name.split('.').next().unwrap_or_default().to_owned());
    let name = match suffix {
        Some(suffix) => format!("{label}.{suffix}"),
        None => label.clone(),
    };
    Some(DocumentTemplate::File { label, path, name })
}

/// KDE's names end with an ellipsis, as its menu asks for the name in a dialog;
/// Oxyde renames in place.
fn strip_ellipsis(name: &str) -> String {
    let name = name.trim_end();
    name.strip_suffix("...")
        .or_else(|| name.strip_suffix('…'))
        .unwrap_or(name)
        .trim_end()
        .to_owned()
}

/// A relative `URL` is read from the folder of the `.desktop` file. `__` names
/// KDE's own actions, such as `__CREATE_SYMLINK__`.
fn source(folder: &Path, url: &str) -> Option<PathBuf> {
    if url.starts_with("__") || url.is_empty() {
        return None;
    }
    let path = if let Some(path) = url
        .strip_prefix("file://")
        .or_else(|| url.strip_prefix("file:"))
    {
        PathBuf::from(path)
    } else if url.contains("://") {
        return None;
    } else {
        PathBuf::from(url)
    };
    Some(if path.is_absolute() {
        path
    } else {
        folder.join(path)
    })
}

/// The `[Desktop Entry]` group of a `.desktop` file.
pub(super) struct Entry {
    keys: Vec<(String, String)>,
}

impl Entry {
    pub(super) fn parse(text: &str) -> Self {
        let mut keys = Vec::new();
        let mut in_entry = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
                continue;
            }
            if let (true, Some((key, value))) = (in_entry, line.split_once('=')) {
                let key = key.trim().to_owned();
                if !keys.iter().any(|(known, _)| *known == key) {
                    keys.push((key, unescape(value.trim())));
                }
            }
        }
        Self { keys }
    }

    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, value)| value.as_str())
    }

    pub(super) fn localized(&self, key: &str, languages: &[String]) -> Option<&str> {
        languages
            .iter()
            .find_map(|language| self.get(&format!("{key}[{language}]")))
            .or_else(|| self.get(key))
    }
}

pub(in crate::platform) fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            text.push(char);
            continue;
        }
        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some(other) => text.push(other),
            None => text.push('\\'),
        }
    }
    text
}

#[cfg(test)]
#[path = "tests/desktop_entries.rs"]
mod tests;
