//! The links of an archive, once its files are written. The decoder only gives their text:
//! which are created, and with what target, is decided here, and nothing is written through
//! one, since they come last.
use super::archive_members::HeldLinks;
use crate::models::error::{ArchiveHoldsLinks, MemberLeft};
use std::path::Path;
use std::sync::Arc;

/// What a view of an archive is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ViewUse {
    /// Members are copied from it: what it cannot hold is left out, and told.
    Copied,
    /// Members leave it, and its archive is rebuilt.
    Moved,
    /// Its archive is rebuilt: one that holds what a rebuild would lose is refused.
    #[default]
    Rebuilt,
    /// Its items are compared with those that come in, and nothing more.
    Compared,
}

/// What becomes of the links and the special files of an archive.
#[derive(Clone, Debug)]
#[cfg_attr(test, allow(dead_code))]
pub(crate) enum LinkPolicy {
    /// An extraction: the links that stay inside its folder are created.
    Create,
    /// As `Create`, in a private folder on the way to another one: every item stays open to its
    /// owner, and the links are left out when their place takes none, for the cause given.
    Aside(Option<MemberLeft>),
    /// One member read alone: told, if it is one.
    Tell,
    /// A view, where a small file stands for each link.
    Hold(ViewUse, Arc<HeldLinks>),
}

impl LinkPolicy {
    /// Whether what a view cannot hold, or an archive that does not prove its content, stops
    /// the decoding.
    #[cfg_attr(test, allow(dead_code))]
    pub fn refuses(&self) -> bool {
        matches!(self, Self::Hold(ViewUse::Moved | ViewUse::Rebuilt, _))
    }

    /// Whether an archive that gives a name twice is refused: it is to be changed, or the
    /// conflicts of its change are looked for, which leave the refusal to it. Elsewhere, the
    /// last member of a name is the one given.
    #[cfg_attr(test, allow(dead_code))]
    pub fn names_repeated(&self) -> bool {
        matches!(
            self,
            Self::Hold(ViewUse::Moved | ViewUse::Rebuilt | ViewUse::Compared, _)
        )
    }

    /// Names the member that bears the name of another, where it is refused.
    #[cfg_attr(test, allow(dead_code))]
    pub fn repeated(&self, name: &str) -> std::io::Result<()> {
        if self.names_repeated() {
            let path = name.into();
            return Err(std::io::Error::other(ArchiveHoldsLinks { path }));
        }
        Ok(())
    }
}

/// A member left out, `/` between names, and why.
pub(crate) type Left = (String, MemberLeft);

/// The members a view does not hold, found by path: a selection may name each of them.
#[derive(Default)]
pub(crate) struct LeftMembers {
    /// In the archive's order.
    members: Vec<Left>,
    /// Their places by path, component by component: a folder's come one after the other.
    by_path: Vec<usize>,
}

impl LeftMembers {
    pub fn new(members: Vec<Left>) -> Self {
        let mut by_path: Vec<usize> = (0..members.len()).collect();
        by_path.sort_by(|a, b| Path::new(&members[*a].0).cmp(Path::new(&members[*b].0)));
        Self { members, by_path }
    }

    /// Those at or below `path`, in the archive's order.
    fn below(&self, path: &Path) -> Vec<&Left> {
        let of = |place: &usize| Path::new(&self.members[*place].0);
        let first = self.by_path.partition_point(|place| of(place) < path);
        let mut places: Vec<usize> = self.by_path[first..]
            .iter()
            .copied()
            .take_while(|place| of(place).starts_with(path))
            .collect();
        places.sort_unstable();
        places.into_iter().map(|at| &self.members[at]).collect()
    }

    pub fn holds(&self, path: &Path) -> bool {
        let of = |place: &usize| Path::new(&self.members[*place].0);
        self.by_path
            .binary_search_by(|place| of(place).cmp(path))
            .is_ok()
    }

    /// Those at or below `path`, by their names from its folder.
    pub fn named_from_folder_of(&self, path: &Path) -> Vec<Left> {
        let folder = path.parent().unwrap_or(Path::new(""));
        self.below(path)
            .into_iter()
            .map(|(name, cause)| {
                let name = Path::new(name).strip_prefix(folder);
                let name = name.unwrap_or(Path::new("")).to_string_lossy();
                (name.replace('\\', "/"), *cause)
            })
            .collect()
    }
}

#[cfg(not(test))]
pub(crate) use creation::{Content, Created, Links};

#[cfg(not(test))]
mod creation {
    use super::*;
    use crate::platform::platform;
    use crate::systems::archive_members::HeldLink;
    use crate::systems::archive_owned_tree::OwnedTree;
    use crate::utils::archive_io_protocol::{invalid, Entry, Special, Timestamp};
    use crate::utils::archive_links::{
        confined_target, hard_target, reparse_target, target_text, Node, Tree,
    };
    use crate::utils::archive_mutation_test::{checkpoint as checkpoint_for_tests, Stage};
    use crate::utils::archive_security::relative_archive_path;
    use std::cell::OnceCell;
    use std::collections::{HashMap, HashSet};
    use std::io::{self, Write};
    use std::path::PathBuf;

    /// What a special member turns out to hold once it is read.
    #[derive(Clone, Debug)]
    pub(crate) enum Content {
        Link(String),
        /// Another name of the member it gives; `copied` when the archive says a copy.
        SameAs {
            target: String,
            copied: bool,
        },
        /// Windows data that is no link: a file whose driver served its content.
        File(Vec<u8>),
        Unreadable,
        Device,
    }

    impl Content {
        fn new(kind: Special, data: Vec<u8>) -> Self {
            let text = || target_text(&data).map(str::to_owned);
            match kind {
                Special::SymbolicLink => text().map(Self::Link),
                Special::HardLink | Special::Copy => text()
                    .and_then(|text| hard_target(&text))
                    .map(|target| Self::SameAs {
                        target,
                        copied: kind == Special::Copy,
                    }),
                Special::WindowsLink => {
                    return match reparse_target(&data) {
                        Some(target) => Self::Link(target),
                        None => Self::File(data),
                    }
                }
                Special::UnreadableLink => None,
                Special::Device => return Self::Device,
            }
            .unwrap_or(Self::Unreadable)
        }

        pub fn node(&self) -> Node {
            match self {
                Self::Link(target) => Node::Link(Some(target.as_str().into())),
                Self::SameAs { target, .. } => Node::HardLink(target.as_str().into()),
                Self::File(data) => Node::File(data.len() as u64),
                Self::Unreadable | Self::Device => Node::Other,
            }
        }
    }

    struct Member {
        id: u64,
        path: String,
        content: Content,
        /// As the archive stores it.
        kind: Special,
        data: Vec<u8>,
        modified: Option<Timestamp>,
    }

    /// A symbolic link to create, or to hold.
    struct Symbolic {
        id: u64,
        path: String,
        target: String,
        /// The member that gives the link, itself unless it is another name of it.
        of: usize,
    }

    /// What `Links::create` did.
    #[derive(Default)]
    pub(crate) struct Created {
        pub left: Vec<Left>,
        /// Each path that is another name of the file or link before it.
        pub shared: Vec<(String, String)>,
    }

    /// The special members of an archive being decoded, in its order.
    pub(crate) struct Links {
        policy: LinkPolicy,
        members: Vec<Member>,
        /// Of the member under way. The protocol bounds each, and all together.
        data: Vec<u8>,
    }

    impl Links {
        pub fn new(policy: LinkPolicy) -> Self {
            Self {
                policy,
                members: Vec::new(),
                data: Vec::new(),
            }
        }

        /// Refuses at its first special file, or link without a usable target, an archive that
        /// is to be rebuilt.
        pub fn announced(&self, entry: &Entry) -> io::Result<()> {
            match entry.special {
                Some(Special::Device | Special::UnreadableLink) => self.refused(&entry.name),
                _ => Ok(()),
            }
        }

        fn refused(&self, name: &str) -> io::Result<()> {
            if self.policy.refuses() {
                return Err(io::Error::other(ArchiveHoldsLinks { path: name.into() }));
            }
            Ok(())
        }

        pub fn read(&mut self, data: &[u8]) {
            self.data.extend_from_slice(data);
        }

        /// The end of a special member. The data to write when it is a file after all.
        pub fn end(&mut self, entry: &Entry) -> io::Result<Option<Vec<u8>>> {
            let kind = entry.special.ok_or_else(invalid)?;
            let data = std::mem::take(&mut self.data);
            match Content::new(kind, data.clone()) {
                Content::File(data) => Ok(Some(data)),
                content => {
                    if matches!(content, Content::Unreadable | Content::Device) {
                        self.refused(&entry.name)?;
                    }
                    let path = relative_archive_path(&entry.name)?;
                    self.members.push(Member {
                        id: entry.id,
                        path: path.to_string_lossy().replace('\\', "/"),
                        content,
                        kind,
                        data,
                        modified: entry.modified,
                    });
                    Ok(None)
                }
            }
        }

        /// Goes on without the member under way.
        pub fn forget(&mut self) {
            self.data.clear();
        }

        /// Goes on without the links of the folders left out.
        pub fn retain(&mut self, kept: impl Fn(&Path) -> bool) {
            self.members.retain(|member| kept(Path::new(&member.path)));
        }

        /// What the selected member is, if it is a special one.
        pub fn selected(self) -> Option<Content> {
            self.members.into_iter().next().map(|member| member.content)
        }

        /// Creates the links once every file of `entries` is written, or the files that stand
        /// for them. `copy` writes the content of its first path under its second one.
        pub fn create<'a>(
            self,
            tree: &mut OwnedTree,
            entries: impl Iterator<Item = &'a Entry>,
            checkpoint: &dyn Fn() -> io::Result<()>,
            copy: &mut dyn FnMut(&mut OwnedTree, &str, &str) -> io::Result<()>,
        ) -> io::Result<Created> {
            let Self {
                policy, members, ..
            } = self;
            if members.is_empty() {
                return Ok(Created::default());
            }
            let files = entries
                .filter(
                    |entry| !matches!(entry.special, Some(kind) if kind != Special::WindowsLink),
                )
                .map(|entry| {
                    let node = if entry.directory {
                        Node::Folder
                    } else {
                        Node::File(entry.size)
                    };
                    (entry.name.as_str(), node)
                });
            // The links after them: those Windows recorded are both.
            let links = members
                .iter()
                .map(|member| (member.path.as_str(), member.content.node()));
            let names = Tree::new(files.chain(links));
            let root = tree.path().to_path_buf();
            let on_disk = |path: &str| -> PathBuf { root.join(path) };
            let mut left: Vec<(u64, String, MemberLeft)> = Vec::new();
            let mut shared = Vec::new();
            let mut symbolic = Vec::new();
            let named = OnceCell::new();
            // The file that stands for `member` at `path`; false when the name is taken.
            let hold = |tree: &mut OwnedTree, path: &str, member: &Member, directory| {
                let LinkPolicy::Hold(_, held) = &policy else {
                    return Ok(false);
                };
                let mut file = match tree.create_file(&on_disk(path)) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
                    file => file?,
                };
                file.write_all(&held.hold(HeldLink {
                    kind: member.kind,
                    data: member.data.clone(),
                    directory,
                }))?;
                if let Some(time) = member.modified {
                    let times = std::fs::FileTimes::new().set_modified(time.system()?);
                    oxyde_core::utils::file_dates::apply(&file, times)?;
                }
                Ok::<_, io::Error>(true)
            };
            // The folders of the links first, so that no link takes the name of one. Those of
            // the links left out too: the archive shows them, and they can be copied.
            let mut blocked = HashSet::new();
            for (at, member) in members.iter().enumerate() {
                checkpoint()?;
                let made = matches!(member.content, Content::Link(_) | Content::SameAs { .. });
                let path = on_disk(&member.path);
                let Some(folder) = path.parent() else {
                    continue;
                };
                match tree.ensure_directory(folder) {
                    // A file of the archive bears the name: nothing is lost with the link.
                    Err(error)
                        if (!made || matches!(policy, LinkPolicy::Hold(..)))
                            && matches!(
                                error.kind(),
                                io::ErrorKind::AlreadyExists | io::ErrorKind::NotADirectory
                            ) =>
                    {
                        if made {
                            blocked.insert(at);
                        }
                    }
                    created => created?,
                }
            }
            for (at, member) in members.iter().enumerate() {
                let (id, path) = (member.id, member.path.clone());
                checkpoint()?;
                let mut leave = |path, cause| left.push((id, path, cause));
                if names.is_folder(&path) || blocked.contains(&at) {
                    leave(path, MemberLeft::NameTaken);
                    continue;
                }
                let copied = match &member.content {
                    Content::Link(target) => {
                        let target = target.clone();
                        symbolic.push(Symbolic {
                            id,
                            path,
                            target,
                            of: at,
                        });
                        continue;
                    }
                    Content::SameAs { copied, .. } => *copied,
                    Content::Device => {
                        leave(path, MemberLeft::Special);
                        continue;
                    }
                    Content::Unreadable | Content::File(_) => {
                        leave(path, MemberLeft::Unreadable);
                        continue;
                    }
                };
                let source = match names.same_file(&path) {
                    Some((source, Node::File(_))) => source.to_owned(),
                    // The same link under another name: its target counts from there.
                    Some((source, Node::Link(Some(target)))) => {
                        let target = target.to_string();
                        shared.push((source.to_owned(), path.clone()));
                        let named = named.get_or_init(|| {
                            let members = members.iter().enumerate();
                            members
                                .map(|(at, member)| (member.path.as_str(), at))
                                .collect::<HashMap<_, _>>()
                        });
                        symbolic.push(Symbolic {
                            id,
                            path,
                            target,
                            of: *named.get(source).ok_or_else(invalid)?,
                        });
                        continue;
                    }
                    // Kept as it is by a rebuild, which cannot give it a content.
                    _ if policy.refuses() && !copied => {
                        if !hold(tree, &path, member, false)? {
                            leave(path, MemberLeft::NameTaken);
                        }
                        continue;
                    }
                    _ => {
                        leave(path, MemberLeft::NoOriginal);
                        continue;
                    }
                };
                let linked = if copied {
                    Err(io::ErrorKind::Unsupported.into())
                } else {
                    tree.link_file(&on_disk(&source), &on_disk(&path))
                };
                let created = match linked {
                    Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                        copy(tree, &source, &path)
                    }
                    linked => linked,
                };
                match created {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        leave(path, MemberLeft::NameTaken)
                    }
                    created => {
                        created?;
                        shared.push((source, path));
                    }
                }
            }
            // The first refusal of the system holds for all of them.
            let mut refused = match policy {
                LinkPolicy::Aside(cause) => cause,
                _ => None,
            };
            for link in symbolic {
                let Symbolic {
                    id,
                    path,
                    target,
                    of,
                } = link;
                checkpoint()?;
                if !matches!(policy, LinkPolicy::Create | LinkPolicy::Aside(_)) {
                    let directory = names.leads_to_folder(&path) || target.ends_with('/');
                    if !hold(tree, &path, &members[of], directory)? {
                        left.push((id, path, MemberLeft::NameTaken));
                    }
                    continue;
                }
                let member = relative_archive_path(&path)?;
                let Some(text) = confined_target(&member, &target) else {
                    left.push((id, path, MemberLeft::Outside));
                    continue;
                };
                if let Some(cause) = refused {
                    left.push((id, path, cause));
                    continue;
                }
                // Windows records what a link leads to. Nothing tells for one that leads
                // nowhere, except a separator at its end.
                let directory = names.leads_to_folder(&path) || text.ends_with('/');
                let modified = members[of].modified.and_then(|time| time.system().ok());
                let link = platform().relative_link(&text, directory).dated(modified);
                let created = tree.create_link(&on_disk(&path), &link);
                let Err(error) = created else {
                    checkpoint_for_tests(Stage::LinkCreated, &on_disk(&path), &root)?;
                    continue;
                };
                let cause = MemberLeft::for_link(&error).ok_or(error)?;
                if cause.holds_for_all() {
                    refused = Some(cause);
                }
                left.push((id, path, cause));
            }
            left.sort_by_key(|(id, ..)| *id);
            let left: Vec<Left> = left
                .into_iter()
                .map(|(_, path, cause)| (path, cause))
                .collect();
            if let Some((name, _)) = left.first().filter(|_| policy.refuses()) {
                return Err(io::Error::other(ArchiveHoldsLinks { path: name.clone() }));
            }
            Ok(Created { left, shared })
        }
    }
}

#[cfg(test)]
#[path = "archive_links/tests/left_members.rs"]
mod tests;
