//! Where the files found are, told from the folders searched: a path starts at the search, not
//! at the disk's root, and a folder is ignored with all it holds.
use crate::i18n::{I18n, Message};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{is_separator, MAIN_SEPARATOR};
use std::sync::Arc;

/// The locations searched, which every path shown starts from.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Roots {
    /// Each without its final separator, and the name it goes by among several.
    list: Vec<(String, String)>,
}

/// A searched location as the tab names it: its folder, or a volume's root as it is.
pub(crate) fn location_name(root: &str) -> String {
    root.trim_end_matches(is_separator)
        .rsplit(is_separator)
        .next()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| root.to_owned())
}

impl Roots {
    pub(crate) fn new(roots: &[String]) -> Self {
        let mut list: Vec<(String, String)> = Vec::with_capacity(roots.len());
        for root in roots {
            let name = location_name(root);
            // Two folders of the same name are told apart by their paths.
            let same = roots
                .iter()
                .filter(|other| location_name(other) == name)
                .count();
            let label = if same > 1 { root.clone() } else { name };
            list.push((root.trim_end_matches(is_separator).to_owned(), label));
        }
        // The innermost first: it names the files of both.
        list.sort_by_key(|(root, _)| std::cmp::Reverse(root.len()));
        Self { list }
    }

    /// Several locations were searched: each names its files.
    pub(crate) fn several(&self) -> bool {
        self.list.len() > 1
    }

    /// `path` from the location searched that holds it, under its name when there are
    /// several. A path of none of them stays whole.
    pub(crate) fn relative<'a>(&self, path: &'a str) -> Cow<'a, str> {
        for (root, label) in &self.list {
            let Some(rest) = path
                .strip_prefix(root.as_str())
                .filter(|rest| rest.starts_with(is_separator))
            else {
                continue;
            };
            let rest = rest.trim_start_matches(is_separator);
            return if self.several() {
                Cow::Owned(format!("{label}{MAIN_SEPARATOR}{rest}"))
            } else {
                Cow::Borrowed(rest)
            };
        }
        Cow::Borrowed(path)
    }

    /// The folder of the file at `path`, as [`relative`](Self::relative) gives it; empty
    /// for a file of the searched folder itself.
    pub(crate) fn folder<'a>(&self, path: &'a str) -> Cow<'a, str> {
        match self.relative(path) {
            Cow::Borrowed(path) => Cow::Borrowed(parent(path)),
            Cow::Owned(path) => Cow::Owned(parent(&path).to_owned()),
        }
    }
}

/// What tells the entries listed apart: the folder of each, from the search's start.
#[derive(Clone)]
pub(crate) struct ResultFolders(pub(crate) Arc<Roots>);

impl ResultFolders {
    pub(crate) fn of(&self, path: &str, i18n: &I18n) -> String {
        let folder = self.0.folder(path);
        if folder.is_empty() {
            i18n.text(Message::ResultsSearchedFolder).to_string()
        } else {
            oxyde_core::utils::path_text::display(&folder)
        }
    }

    /// What [`of`](Self::of) tells of the files in `folder`.
    pub(crate) fn name(&self, folder: &str, i18n: &I18n) -> String {
        let folder = folder.trim_end_matches(is_separator);
        self.of(&format!("{folder}{MAIN_SEPARATOR}_"), i18n)
    }
}

/// `folder`'s own folder, empty at the search's start.
fn parent(path: &str) -> &str {
    path.rfind(is_separator).map_or("", |end| &path[..end])
}

/// The folder `first` and `second` are both in, themselves included.
pub(crate) fn shared_folder<'a>(first: &'a str, second: &str) -> &'a str {
    if first == second {
        return first;
    }
    let mut shared = 0;
    let mut ends = first
        .match_indices(is_separator)
        .map(|(end, _)| end)
        .chain([first.len()]);
    let mut others = second.split(is_separator);
    let mut start = 0;
    while let (Some(end), Some(other)) = (ends.next(), others.next()) {
        if &first[start..end] != other {
            break;
        }
        shared = end;
        start = end + 1;
    }
    &first[..shared]
}

/// Whether `folder` is `ancestor` or in it.
pub(crate) fn within(folder: &str, ancestor: &str) -> bool {
    folder
        .strip_prefix(ancestor)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(is_separator))
}

/// Whether `folder` is ignored, itself or with one that holds it.
pub(crate) fn is_ignored(folder: &str, ignored: &BTreeSet<String>) -> bool {
    ignored.iter().any(|ancestor| within(folder, ancestor))
}

/// A folder holding files found, in the order the tree shows them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    pub(crate) path: String,
    pub(crate) depth: usize,
    /// The results in it, or the groups of duplicates with a copy there.
    pub(crate) count: usize,
    pub(crate) has_folders: bool,
}

impl Folder {
    pub(crate) fn name(&self) -> &str {
        self.path
            .rsplit(is_separator)
            .next()
            .unwrap_or(self.path.as_str())
    }
}

/// Counts, for every folder, the results in it.
#[derive(Default)]
pub(crate) struct FolderCounts {
    counts: HashMap<String, usize>,
}

impl FolderCounts {
    /// Adds one result: a file in its folder, or a group whose copies are in `folders`.
    pub(crate) fn add<'a>(&mut self, folders: impl Iterator<Item = Cow<'a, str>>) {
        let mut seen: HashSet<String> = HashSet::new();
        for folder in folders {
            let mut path = folder.as_ref();
            while !path.is_empty() && !seen.contains(path) {
                seen.insert(path.to_owned());
                path = parent(path);
            }
        }
        for folder in seen {
            *self.counts.entry(folder).or_default() += 1;
        }
    }

    /// The tree, each folder followed by those it holds, the busiest first.
    pub(crate) fn tree(self) -> Vec<Folder> {
        let mut children: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();
        for (path, count) in &self.counts {
            children
                .entry(parent(path))
                .or_default()
                .push((path, *count));
        }
        for folders in children.values_mut() {
            folders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        }
        let mut tree = Vec::with_capacity(self.counts.len());
        let mut pending = held(&children, "", 0);
        while let Some((path, count, depth)) = pending.pop() {
            tree.push(Folder {
                path: path.to_owned(),
                depth,
                count,
                has_folders: children.contains_key(path),
            });
            pending.extend(held(&children, path, depth + 1));
        }
        tree
    }
}

/// The folders of `path` with their counts and `depth`, the first one last: a stack's top.
fn held<'a>(
    children: &HashMap<&'a str, Vec<(&'a str, usize)>>,
    path: &str,
    depth: usize,
) -> Vec<(&'a str, usize, usize)> {
    children
        .get(path)
        .into_iter()
        .flat_map(|folders| folders.iter().rev())
        .map(|(path, count)| (*path, *count, depth))
        .collect()
}

/// The rows of `tree` with only the folders of `expanded` unfolded.
pub(crate) fn unfolded(tree: &[Folder], expanded: &BTreeSet<String>) -> Vec<usize> {
    let mut rows = Vec::new();
    // Under a folded folder, everything deeper is passed over.
    let mut folded = None;
    for (index, folder) in tree.iter().enumerate() {
        if folded.is_some_and(|depth| folder.depth > depth) {
            continue;
        }
        folded = (!expanded.contains(&folder.path)).then_some(folder.depth);
        rows.push(index);
    }
    rows
}

#[cfg(test)]
#[path = "tests/folders.rs"]
mod tests;
