//! The links of an archive, as text: which target a link may keep on the disk, and where it
//! leads inside its archive. Nothing here touches a file system, and every text is hostile.
use super::archive_io_protocol::Special;
use super::archive_io_state::name_key;
use super::archive_security::{relative_archive_path, windows_unsafe};
use crate::models::file_entry::{ArchiveMember, FileEntry};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;

/// The longest target, as Linux allows it.
pub const MAX_TARGET: usize = 4096;
/// The largest Windows link, as Windows allows it.
pub const MAX_REPARSE: usize = 16 * 1024;
/// Those of one archive, together.
pub const MAX_TARGETS: usize = 16 * 1024 * 1024;
/// Links followed for one path, as Linux does.
const MAX_HOPS: usize = 40;
/// Names looked at for all the links of a listing, one more for each 32 bytes: links to links
/// may cost far more than the archive that holds them.
const MAX_STEPS: usize = 4_000_000;

/// The text of a target, or None for one that names nothing here.
pub fn target_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.is_empty() && text.len() <= MAX_TARGET && !text.chars().any(char::is_control))
        .then_some(text)
}

fn absolute(target: &str) -> bool {
    let bytes = target.as_bytes();
    target.starts_with(['/', '\\'])
        // A drive: refused on Linux too, where the link would lead nowhere.
        || (bytes.first().is_some_and(u8::is_ascii_alphabetic)
            && bytes.get(1) == Some(&b':')
            && matches!(bytes.get(2), None | Some(b'/' | b'\\')))
}

/// Between the names of a member, whatever system wrote them.
const EITHER: &[char] = &['/', '\\'];
/// Between those of a target, as this system reads it: `\` is an ordinary character elsewhere.
const HERE: &[char] = if cfg!(windows) { EITHER } else { &['/'] };

fn parts<'a>(
    path: &'a str,
    separators: &'static [char],
) -> impl DoubleEndedIterator<Item = &'a str> {
    path.split(separators)
        .filter(|part| !part.is_empty() && *part != ".")
}

/// The target a link at `member` may keep, on Windows with `/` between names, or None when
/// following it could leave the folder the archive is extracted to.
///
/// `..` only counts before any name. The folders that hold the link are made by the
/// extraction, so these first steps lead where they are counted. After a name, which may
/// itself be a link, `..` would lead beside that link's target instead.
///
/// Outside Windows a `\` stays as it is, in a name that no member bears. On a volume or a share
/// of Windows the same link may be read with a `\` that separates: it must stay inside then too.
pub fn confined_target(member: &Path, target: &str) -> Option<String> {
    let target = target_text(target.as_bytes())?;
    // Windows records it twice in the data of the link.
    if absolute(target) || (cfg!(windows) && target.encode_utf16().count() > MAX_REPARSE / 5) {
        return None;
    }
    let above = member.components().count().checked_sub(1)?;
    if ![HERE, EITHER]
        .into_iter()
        .all(|separators| stays_inside(above, target, separators))
    {
        return None;
    }
    Some(if cfg!(windows) {
        target.replace('\\', "/")
    } else {
        target.to_owned()
    })
}

/// Whether `target` stays below the folder `above` levels over the one that holds its link.
fn stays_inside(mut above: usize, target: &str, separators: &'static [char]) -> bool {
    let mut named = false;
    for part in parts(target, separators) {
        if part == ".." {
            if named || above == 0 {
                return false;
            }
            above -= 1;
        } else if cfg!(windows) && windows_unsafe(part) {
            return false;
        } else {
            named = true;
        }
    }
    true
}

/// The target of a Windows link (symbolic link, junction, link of WSL), from the data its
/// file system records, which 7-Zip keeps as the content of the member. As this system writes
/// it: with `/` between names elsewhere.
pub fn reparse_target(data: &[u8]) -> Option<String> {
    let text = reparse_text(data)?;
    Some(if data.starts_with(&WSL.to_le_bytes()) {
        text
    } else {
        from_windows(text)
    })
}

/// A target that Windows wrote, as this system writes it.
pub fn from_windows(target: String) -> String {
    if cfg!(windows) {
        target
    } else {
        target.replace('\\', "/")
    }
}

/// The mark of a link of WSL, whose target is that of a Linux link.
pub const WSL: u32 = 0xA000_001D;

/// The same as Windows records it.
pub fn reparse_text(data: &[u8]) -> Option<String> {
    let number = |at: usize| Some(u16::from_le_bytes(*data.get(at..)?.first_chunk()?) as usize);
    let names = match u32::from_le_bytes(*data.first_chunk()?) {
        0xA000_000C => 20,
        0xA000_0003 => 16,
        // WSL: a version, then the text.
        WSL => return target_text(data.get(12..)?).map(str::to_owned),
        _ => return None,
    };
    let name = |at: usize| {
        let start = names + number(at)?;
        let bytes = data.get(start..start + number(at + 2)?)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        let text = String::from_utf16(&units).ok()?;
        target_text(text.as_bytes()).map(str::to_owned)
    };
    // The name shown to the user, then the one Windows follows.
    name(12).or_else(|| name(8))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Folder,
    File(u64),
    /// None: the target is not known yet ([`Tree::learn`]).
    Link(Option<Box<str>>),
    HardLink(Box<str>),
    /// Leads nowhere: a special file, a link that cannot be read.
    Other,
}

impl Node {
    pub fn of(entry: &FileEntry) -> Self {
        match entry.archive_member.as_deref() {
            None if entry.is_dir => Self::Folder,
            None => Self::File(entry.size),
            Some(ArchiveMember::SymbolicLink(target)) => Self::Link(target.clone()),
            Some(ArchiveMember::HardLink(target)) => Self::HardLink(target.clone()),
            Some(ArchiveMember::UnreadableLink | ArchiveMember::Special) => Self::Other,
        }
    }
}

/// Where a path of the archive leads, `/` between names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    Folder(String),
    File(String),
    /// Outside the archive, nowhere, or in circles.
    Nowhere,
    /// The target of this link is needed first.
    Unread(String),
}

/// The members of an archive by path, the folders that only appear in names included. Each is
/// found from the folder that holds it: a long path costs no more than its names.
pub struct Tree {
    /// The archive itself is the first.
    members: Vec<Member>,
    children: HashMap<(usize, String), usize>,
    steps: Cell<usize>,
}

struct Member {
    folder: usize,
    /// As the archive gives it.
    path: String,
    node: Node,
}

const ROOT: usize = 0;

/// The next name of `path`, which keeps what follows.
fn next_part<'a>(path: &mut &'a str, separators: &'static [char]) -> Option<&'a str> {
    loop {
        let rest = path.trim_start_matches(separators);
        let end = rest.find(separators).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        *path = after;
        match part {
            "" => return None,
            "." => {}
            part => return Some(part),
        }
    }
}

fn key(folder: usize, part: &str) -> (usize, String) {
    (folder, name_key(Path::new(part)))
}

impl Tree {
    pub fn new<'a>(members: impl IntoIterator<Item = (&'a str, Node)>) -> Self {
        let mut tree = Self {
            members: vec![Member {
                folder: ROOT,
                path: String::new(),
                node: Node::Folder,
            }],
            children: HashMap::new(),
            steps: Cell::new(MAX_STEPS),
        };
        for (path, node) in members {
            tree.add(path, node);
        }
        tree
    }

    fn add(&mut self, path: &str, node: Node) {
        let mut names: Vec<&str> = parts(path, EITHER).collect();
        let Some(last) = names.pop() else {
            return;
        };
        let mut folder = ROOT;
        let mut above = String::new();
        for name in names {
            above.push_str(name);
            folder = self.child(folder, name, &above);
            self.members[folder].node = Node::Folder;
            above.push('/');
        }
        above.push_str(last);
        let member = self.child(folder, last, &above);
        // A folder with members stays one, whatever else bears its name.
        let known = &mut self.members[member].node;
        if *known != Node::Folder {
            *known = match node {
                Node::HardLink(target) => match hard_target(&target) {
                    Some(target) => Node::HardLink(target.into()),
                    None => Node::Other,
                },
                node => node,
            };
        }
    }

    /// The member `name` of `folder`, made when it is new.
    fn child(&mut self, folder: usize, name: &str, path: &str) -> usize {
        let next = self.members.len();
        let member = *self.children.entry(key(folder, name)).or_insert(next);
        if member == next {
            self.members.push(Member {
                folder,
                path: path.to_owned(),
                node: Node::Other,
            });
        }
        member
    }

    /// Counts one name read from `text`; false once too many were.
    fn step(&self, before: &str, after: &str) -> bool {
        let read = 1 + (before.len() - after.len()) / 32;
        let left = self.steps.get().saturating_sub(read);
        self.steps.set(left);
        left != 0
    }

    /// The member at `path`, no link followed. `counted`: its names are, as those of a target.
    fn at(&self, path: &str, counted: bool) -> Option<usize> {
        let mut member = ROOT;
        let mut rest = path;
        loop {
            let before = rest;
            let part = next_part(&mut rest, EITHER);
            if counted && !self.step(before, rest) {
                return None;
            }
            let Some(part) = part else {
                return Some(member);
            };
            member = *self.children.get(&key(member, part))?;
        }
    }

    pub fn is_folder(&self, path: &str) -> bool {
        self.at(path, false)
            .is_some_and(|member| self.members[member].node == Node::Folder)
    }

    /// Whether the link at `path` leads to a folder of the archive.
    pub fn leads_to_folder(&self, path: &str) -> bool {
        matches!(self.resolve(path), Resolved::Folder(_))
    }

    /// What a link whose content was read turns out to be.
    pub fn learn(&mut self, path: &str, read: Node) {
        if let Some(member) = self.at(path, false) {
            self.members[member].node = read;
        }
    }

    /// The member that `path` is the same file as: through hard links only.
    pub fn same_file(&self, path: &str) -> Option<(&str, &Node)> {
        let member = &self.members[self.same_member(self.at(path, true)?)?];
        Some((&member.path, &member.node))
    }

    fn same_member(&self, mut member: usize) -> Option<usize> {
        for _ in 0..MAX_HOPS {
            match &self.members[member].node {
                Node::HardLink(target) => member = self.at(target, true)?,
                _ => return Some(member),
            }
        }
        None
    }

    /// Where `path` leads, following each link met, its last name included.
    pub fn resolve(&self, path: &str) -> Resolved {
        // The end of `path`, then of the target of each link followed on the way, and what
        // separates their names.
        let mut left = vec![(path, EITHER)];
        let mut found = ROOT;
        let mut hops = 0;
        while let Some((rest, separators)) = left.last_mut() {
            let before = *rest;
            let part = next_part(rest, separators);
            if !self.step(before, rest) {
                return Resolved::Nowhere;
            }
            let Some(part) = part else {
                left.pop();
                continue;
            };
            if part == ".." {
                if found == ROOT {
                    return Resolved::Nowhere;
                }
                found = self.members[found].folder;
                continue;
            }
            let member = self.children.get(&key(found, part));
            let Some(member) = member.and_then(|member| self.same_member(*member)) else {
                return Resolved::Nowhere;
            };
            // Under the name the archive gives it, on Windows whatever the case asked.
            let path = || self.members[member].path.clone();
            match &self.members[member].node {
                Node::Folder => found = member,
                Node::File(_)
                    if left
                        .iter()
                        .all(|(rest, separators)| parts(rest, separators).next().is_none()) =>
                {
                    return Resolved::File(path())
                }
                Node::File(_) | Node::Other | Node::HardLink(_) => return Resolved::Nowhere,
                Node::Link(None) => return Resolved::Unread(path()),
                Node::Link(Some(target)) => {
                    hops += 1;
                    if hops > MAX_HOPS || absolute(target) {
                        return Resolved::Nowhere;
                    }
                    left.push((target, HERE));
                }
            }
        }
        Resolved::Folder(self.members[found].path.clone())
    }
}

/// What a listing says of a special member. `target`: None when it was not read.
pub fn listed(kind: Special, target: Option<&[u8]>) -> Box<ArchiveMember> {
    let text = target.map(|target| match kind {
        Special::WindowsLink => reparse_target(target),
        _ => target_text(target).map(str::to_owned),
    });
    Box::new(match (kind, text) {
        (Special::Device, _) => ArchiveMember::Special,
        (Special::UnreadableLink, _) | (_, Some(None)) => ArchiveMember::UnreadableLink,
        (Special::SymbolicLink | Special::WindowsLink, text) => {
            ArchiveMember::SymbolicLink(text.flatten().map(Into::into))
        }
        (Special::HardLink | Special::Copy, Some(Some(target))) => {
            ArchiveMember::HardLink(target.into())
        }
        (Special::HardLink | Special::Copy, None) => ArchiveMember::UnreadableLink,
    })
}

/// Shows the links of a whole index as those of a disk: whether they lead to a folder or
/// nowhere. A hard link is the file it shares, with its size.
pub fn settle(archive: &Path, entries: &mut [FileEntry]) {
    if entries.iter().all(|entry| entry.archive_member.is_none()) {
        return;
    }
    let relative = |entry: &FileEntry| {
        Path::new(&entry.path)
            .strip_prefix(archive)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let paths: Vec<String> = entries.iter().map(relative).collect();
    let tree = Tree::new(
        paths
            .iter()
            .zip(&*entries)
            .map(|(path, entry)| (path.as_str(), Node::of(entry))),
    );
    for (path, entry) in paths.iter().zip(entries) {
        let Some(member) = entry.archive_member.as_deref() else {
            continue;
        };
        if tree.is_folder(path) {
            entry.archive_member = None;
            entry.is_dir = true;
            entry.size = 0;
            continue;
        }
        entry.size = 0;
        match member {
            ArchiveMember::SymbolicLink(_) => {
                entry.is_symlink = true;
                match tree.resolve(path) {
                    Resolved::Folder(_) => entry.is_dir = true,
                    Resolved::File(_) | Resolved::Unread(_) => {}
                    Resolved::Nowhere => entry.is_broken_link = true,
                }
            }
            ArchiveMember::HardLink(_) => match tree.same_file(path) {
                Some((_, Node::File(size))) => entry.size = *size,
                Some((_, Node::Link(_))) => entry.is_symlink = true,
                _ => {
                    entry.is_symlink = true;
                    entry.is_broken_link = true;
                }
            },
            ArchiveMember::UnreadableLink => {
                entry.is_symlink = true;
                entry.is_broken_link = true;
            }
            ArchiveMember::Special => {}
        }
    }
}

/// The path of `target`, the name a hard link gives, inside the archive.
pub fn hard_target(target: &str) -> Option<String> {
    let path = relative_archive_path(target).ok()?;
    (!path.as_os_str().is_empty()).then(|| path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
#[path = "archive_links/tests/hostile.rs"]
mod tests;
