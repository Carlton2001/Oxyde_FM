//! The groups a duplicate search found, as the table of its tab lists them: what each says
//! of its files, and which ones the filters show, in what order. Built off the UI thread.
use super::folders::{is_ignored, shared_folder, Folder, FolderCounts, Roots};
use crate::workspace::{resolve_native_kinds, FileFilters, SortDirection};
use oxyde_core::utils::compare_natural;
use oxyde_platform_api::models::{DuplicateContent, FileEntry};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A group's rank in the search, then the part of its files that share their contents:
/// comparing a group may split it.
pub(crate) type GroupId = (u32, u32);

/// A row of the table.
#[derive(Debug)]
pub(crate) struct Group {
    pub(crate) id: GroupId,
    /// The name of its first file, which the others share when names were compared.
    pub(crate) name: String,
    /// Its smallest and largest file, which only a search by name tells apart.
    pub(crate) sizes: (u64, u64),
    /// The folder that holds them all, from the search's start.
    pub(crate) folder: String,
    /// When its newest file was modified.
    pub(crate) modified: u64,
    pub(crate) content: DuplicateContent,
    /// Its files among the listing's entries, the first one first.
    members: Vec<usize>,
}

impl Group {
    pub(crate) fn copies(&self) -> usize {
        self.members.len()
    }
}

/// Everything a search found and that is still there.
#[derive(Default)]
pub(crate) struct Listing {
    pub(crate) entries: Arc<Vec<FileEntry>>,
    pub(crate) groups: Vec<Group>,
    pub(crate) roots: Roots,
    /// The files of the largest group.
    pub(crate) most_copies: usize,
    /// A group has files of different sizes, found by their name alone.
    pub(crate) several_sizes: bool,
}

impl Listing {
    /// Blocking: it asks the system for the kind of each extension.
    pub(super) fn new(mut entries: Vec<FileEntry>, roots: &[String]) -> Self {
        resolve_native_kinds(&mut entries);
        let roots = Roots::new(roots);
        let mut members: BTreeMap<GroupId, Vec<usize>> = BTreeMap::new();
        for (index, entry) in entries.iter().enumerate() {
            let member = entry.duplicate.unwrap_or_default();
            members
                .entry((member.group, member.part))
                .or_default()
                .push(index);
        }
        let groups: Vec<Group> = members
            .into_iter()
            .map(|(id, mut members)| {
                members.sort_by(|a, b| entries[*a].path.cmp(&entries[*b].path));
                Group::of(id, members, &entries, &roots)
            })
            .collect();
        Self {
            entries: Arc::new(entries),
            roots,
            most_copies: groups.iter().map(Group::copies).max().unwrap_or_default(),
            several_sizes: groups.iter().any(|group| group.sizes.0 != group.sizes.1),
            groups,
        }
    }

    pub(crate) fn files<'a>(&'a self, group: &'a Group) -> impl Iterator<Item = &'a FileEntry> {
        group.members.iter().map(|index| &self.entries[*index])
    }

    pub(crate) fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups
            .binary_search_by_key(&id, |group| group.id)
            .ok()
            .map(|index| &self.groups[index])
    }

    /// What the table shows by `criteria`.
    pub(super) fn shown(self: &Arc<Self>, criteria: &Criteria, today: chrono::NaiveDate) -> Shown {
        let passes = criteria.filters.matcher(today);
        let text = Text::new(&criteria.text);
        let mut folders = criteria.folders.then(FolderCounts::default);
        let mut groups = Vec::new();
        let mut files = 0;
        for (index, group) in self.groups.iter().enumerate() {
            let mut kept = false;
            let mut outside = false;
            for file in self.files(group) {
                if !passes(file) || !text.matches(file, &self.roots) {
                    continue;
                }
                kept = true;
                // Ignored, a copy is as if not there: the group stays by another one.
                if criteria.ignored.is_empty()
                    || !is_ignored(&self.roots.folder(&file.path), &criteria.ignored)
                {
                    outside = true;
                    break;
                }
            }
            // The tree still counts what it hides, for a folder to be taken back.
            if let Some(folders) = folders.as_mut().filter(|_| kept) {
                folders.add(self.files(group).map(|file| self.roots.folder(&file.path)));
            }
            if outside {
                groups.push(index);
                files += group.copies();
            }
        }
        groups.sort_by(|a, b| {
            let (a, b) = (&self.groups[*a], &self.groups[*b]);
            let order = criteria.column.compare(a, b);
            match criteria.direction {
                SortDirection::Ascending => order,
                SortDirection::Descending => order.reverse(),
            }
            .then_with(|| a.id.cmp(&b.id))
        });
        Shown {
            listing: self.clone(),
            groups,
            files,
            folders: folders.map(|folders| folders.tree()).unwrap_or_default(),
        }
    }
}

impl Group {
    fn of(id: GroupId, members: Vec<usize>, entries: &[FileEntry], roots: &Roots) -> Self {
        let files = || members.iter().map(|index| &entries[*index]);
        let first = &entries[members[0]];
        let mut folder = roots.folder(&first.path);
        for file in files().skip(1) {
            let shared = shared_folder(&folder, &roots.folder(&file.path)).len();
            match &mut folder {
                Cow::Borrowed(folder) => *folder = &folder[..shared],
                Cow::Owned(folder) => folder.truncate(shared),
            }
        }
        let folder = folder.into_owned();
        Self {
            id,
            name: first.name.clone(),
            sizes: files().fold((first.size, first.size), |(min, max), file| {
                (min.min(file.size), max.max(file.size))
            }),
            folder,
            modified: files().map(|file| file.modified).max().unwrap_or_default(),
            content: first.duplicate.unwrap_or_default().content,
            members,
        }
    }
}

/// The columns of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GroupColumn {
    Name,
    Copies,
    Size,
    Folder,
    Modified,
}

impl GroupColumn {
    fn compare(self, a: &Group, b: &Group) -> Ordering {
        match self {
            Self::Name => compare_natural(&a.name, &b.name),
            Self::Copies => a.copies().cmp(&b.copies()),
            // By the largest file: what a group may take.
            Self::Size => (a.sizes.1, a.sizes.0).cmp(&(b.sizes.1, b.sizes.0)),
            Self::Folder => compare_natural(&a.folder, &b.folder),
            Self::Modified => a.modified.cmp(&b.modified),
        }
    }

    /// The direction a first click sorts in: texts from the start, the most copied, the
    /// largest and the newest first.
    pub(super) fn first_direction(self) -> SortDirection {
        match self {
            Self::Name | Self::Folder => SortDirection::Ascending,
            Self::Copies | Self::Size | Self::Modified => SortDirection::Descending,
        }
    }
}

/// What decides the groups shown and their order.
#[derive(Clone)]
pub(super) struct Criteria {
    /// The column filters of the tab: a group stays by any of its files.
    pub(super) filters: FileFilters,
    pub(super) text: String,
    /// Folders left out, from the search's start.
    pub(super) ignored: BTreeSet<String>,
    pub(super) column: GroupColumn,
    pub(super) direction: SortDirection,
    /// The tree of folders is shown, and counted.
    pub(super) folders: bool,
}

/// What the table shows of a listing.
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) listing: Arc<Listing>,
    /// Indices of the listing's groups, in display order.
    pub(crate) groups: Vec<usize>,
    /// The files of those groups.
    pub(crate) files: usize,
    pub(crate) folders: Vec<Folder>,
}

/// The text of the filter field, a pattern once it holds `*` or `?`, as in quick search.
struct Text {
    text: String,
    pattern: Option<glob::Pattern>,
}

impl Text {
    fn new(text: &str) -> Self {
        let text = text.trim().to_lowercase();
        let pattern = text
            .contains(['*', '?'])
            .then(|| glob::Pattern::new(&text).ok())
            .flatten();
        Self { text, pattern }
    }

    /// Whether the name of `file`, or its path from the search's start, holds the text.
    fn matches(&self, file: &FileEntry, roots: &Roots) -> bool {
        if self.text.is_empty() {
            return true;
        }
        let path = roots.relative(&file.path).to_lowercase();
        match &self.pattern {
            Some(pattern) => pattern.matches(&file.name.to_lowercase()) || pattern.matches(&path),
            None => path.contains(&self.text) || file.name.to_lowercase().contains(&self.text),
        }
    }
}

#[cfg(test)]
#[path = "tests/groups.rs"]
mod tests;
