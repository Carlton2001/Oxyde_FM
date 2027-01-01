//! New names given as a list: pasted, imported from a text file, or copied out with the
//! current ones. A list of pairs (current, new) is matched by name, whatever its order;
//! a list of names alone follows the rows shown.
use super::banner::Banner;
use super::BatchRenameWindow;
use gpui::*;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

/// What a list of names says.
#[derive(Debug, PartialEq)]
pub(super) enum Names {
    /// One name per row, in the order shown.
    Ordered(Vec<String>),
    /// The new name of each current one.
    Matched(Vec<(String, String)>),
}

/// A cell of a spreadsheet's line, without the quotes it may add.
fn cell(text: &str) -> String {
    let text = text.trim_matches(|char: char| char == '\r' || char == ' ');
    let quoted = text.len() >= 2 && text.starts_with('"') && text.ends_with('"');
    match quoted {
        true => text[1..text.len() - 1].replace("\"\"", "\""),
        false => text.to_owned(),
    }
}

/// The line cut at its first separator outside quotes.
fn pair(line: &str, separator: char) -> Option<(String, String)> {
    let mut quoted = false;
    for (index, char) in line.char_indices() {
        if char == '"' {
            quoted = !quoted;
        } else if char == separator && !quoted {
            let rest = &line[index + char.len_utf8()..];
            return Some((cell(&line[..index]), cell(rest)));
        }
    }
    None
}

/// Reads a list: pairs when every line holds a tab, or else a semicolon.
pub(super) fn parse(text: &str) -> Names {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    for separator in ['\t', ';'] {
        let pairs: Option<Vec<_>> = lines.iter().map(|line| pair(line, separator)).collect();
        if let Some(pairs) = pairs.filter(|pairs| !pairs.is_empty()) {
            return Names::Matched(pairs);
        }
    }
    Names::Ordered(lines.into_iter().map(cell).collect())
}

/// The rows each new name goes to, the lines left without a row, and the rows a list in
/// order left without a name: a list of pairs may name only some of them.
/// `rows` are the targets in the order shown, with their current names.
pub(super) fn assign(
    names: Names,
    rows: &[(usize, String)],
) -> (Vec<(usize, String)>, usize, usize) {
    match names {
        Names::Ordered(names) => {
            let given = names.len().min(rows.len());
            let pairs = rows.iter().zip(names.iter());
            let pairs = pairs.map(|((row, _), name)| (*row, name.clone()));
            (pairs.collect(), names.len() - given, rows.len() - given)
        }
        Names::Matched(pairs) => {
            // Entries of several folders may share a name: each takes the next line
            // giving it, in the order shown, as the names were copied.
            let mut by_name: HashMap<&str, VecDeque<usize>> = HashMap::new();
            for (row, name) in rows {
                by_name.entry(name).or_default().push_back(*row);
            }
            let mut given = Vec::new();
            let mut ignored = 0;
            for (current, new) in pairs {
                let rows = by_name.get_mut(current.as_str());
                match rows.and_then(VecDeque::pop_front) {
                    Some(row) => given.push((row, new)),
                    None => ignored += 1,
                }
            }
            (given, ignored, 0)
        }
    }
}

impl BatchRenameWindow {
    /// The rows a list applies to: those selected when several are, or else those shown
    /// and checked, in the order shown.
    fn list_rows(&self) -> Vec<usize> {
        let shown = self.visible.iter().copied();
        if self.selected.len() > 1 {
            return shown.filter(|row| self.selected.contains(row)).collect();
        }
        shown.filter(|row| self.is_included(*row)).collect()
    }

    fn current_name(&self, row: usize) -> Option<String> {
        let path = self.paths.get(row)?;
        Some(path.file_name()?.to_string_lossy().into_owned())
    }

    /// Copies the current and new names of the rows, a tab between them.
    pub(super) fn copy_names(&self, cx: &mut Context<Self>) {
        let lines = self.list_rows().into_iter().filter_map(|row| {
            let new = &self.evaluation.rows.get(row)?.name;
            Some(format!("{}\t{new}", self.current_name(row)?))
        });
        let text = lines.collect::<Vec<_>>().join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub(super) fn paste_names(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        if let Some(text) = text {
            self.take_names(&text, cx);
        }
    }

    /// Types each name of the list as a correction of its row.
    pub(super) fn take_names(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.publishing.is_some() {
            return;
        }
        let rows: Vec<(usize, String)> = self
            .list_rows()
            .into_iter()
            .filter_map(|row| Some((row, self.current_name(row)?)))
            .collect();
        let (given, ignored, short) = assign(parse(text), &rows);
        let paths: Vec<(PathBuf, String)> = given
            .into_iter()
            .filter(|(_, name)| !name.is_empty())
            .filter_map(|(row, name)| Some((self.paths.get(row)?.clone(), name)))
            .collect();
        if paths.is_empty() && ignored == 0 {
            return;
        }
        self.editing = None;
        for (path, name) in paths {
            self.manual.insert(path, name);
        }
        self.refresh(cx);
        self.banner = (ignored > 0 || short > 0).then_some(Banner::Names { ignored, short });
        cx.notify();
    }

    pub(super) fn import_names(&mut self, window: &Window, cx: &mut Context<Self>) {
        use crate::i18n::{I18nContext, Message};
        use crate::platform::{FileTypeFilter, FileTypePattern};
        let title = cx.i18n().text(Message::BatchImportNamesTitle).to_string();
        let accept = cx.i18n().text(Message::BatchImportAccept).to_string();
        let globs = ["*.txt", "*.csv", "*.tsv"].map(|glob| FileTypePattern::Glob(glob.into()));
        let filters = vec![FileTypeFilter {
            name: "TXT, CSV".into(),
            patterns: globs.to_vec(),
        }];
        let start = self.start(cx);
        let this = cx.entity().downgrade();
        let handle = window.window_handle();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_file(
                title,
                accept,
                start,
                filters,
                window,
                cx,
                move |_, path, cx| {
                    let _ = this.update(cx, |this, cx| this.read_names(path, handle, cx));
                },
            );
        });
    }

    fn read_names(&mut self, path: PathBuf, window: AnyWindowHandle, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let read = async move {
                use std::io::Read;
                let mut bytes = Vec::new();
                let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
                let read = file.take(super::library::MAX_FILE).read_to_end(&mut bytes);
                read.map_err(|error| error.to_string())?;
                Ok::<_, String>(String::from_utf8_lossy(&bytes).into_owned())
            };
            let result = cx.background_spawn(read).await;
            let _ = window.update(cx, |_, _, cx| {
                let _ = this.update(cx, |this, cx| match result {
                    Ok(text) => this.take_names(&text, cx),
                    Err(error) => {
                        this.banner = Some(Banner::Unread(error));
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/names_list.rs"]
mod tests;
