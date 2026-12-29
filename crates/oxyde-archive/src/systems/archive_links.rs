//! The links of an archive, once its files are written. The decoder only gives their text:
//! which are created, and with what target, is decided here, and nothing is written through
//! one, since they come last.
use crate::models::error::MemberLeft;
use std::path::Path;

/// What becomes of the links and the special files of an archive decoded whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LinkPolicy {
    /// An extraction: the links that stay inside its folder are created.
    #[cfg_attr(test, allow(dead_code))]
    Create,
    /// A view that files are copied from: only files, hard links included.
    LeaveOut,
    /// A view its archive is rebuilt from, which would lose them.
    #[default]
    Refuse,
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
pub(crate) use creation::{Content, Links};

#[cfg(not(test))]
mod creation {
    use super::*;
    use crate::models::error::{ArchiveHoldsLinks, LINKS_NOT_HELD, LINK_RIGHT_MISSING};
    use crate::platform::platform;
    use crate::systems::archive_owned_tree::OwnedTree;
    use crate::utils::archive_io_protocol::{invalid, Entry, Special};
    use crate::utils::archive_links::{
        confined_target, hard_target, reparse_target, target_text, Node, Tree,
    };
    use crate::utils::archive_mutation_test::{checkpoint as checkpoint_for_tests, Stage};
    use crate::utils::archive_security::relative_archive_path;
    use std::io;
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

        /// Refuses the archive at its first link when it is to be rebuilt. The data of Windows
        /// must be read first: a file whose driver served its content bears the same mark.
        pub fn announced(&self, entry: &Entry) -> io::Result<()> {
            match entry.special {
                None | Some(Special::WindowsLink) => Ok(()),
                Some(_) => self.accepted(entry),
            }
        }

        fn accepted(&self, entry: &Entry) -> io::Result<()> {
            if self.policy == LinkPolicy::Refuse {
                return Err(io::Error::other(ArchiveHoldsLinks {
                    path: entry.name.clone(),
                }));
            }
            Ok(())
        }

        pub fn read(&mut self, data: &[u8]) {
            self.data.extend_from_slice(data);
        }

        /// The end of a special member. The data to write when it is a file after all.
        pub fn end(&mut self, entry: &Entry) -> io::Result<Option<Vec<u8>>> {
            let kind = entry.special.ok_or_else(invalid)?;
            match Content::new(kind, std::mem::take(&mut self.data)) {
                Content::File(data) => Ok(Some(data)),
                content => {
                    self.accepted(entry)?;
                    let path = relative_archive_path(&entry.name)?;
                    self.members.push(Member {
                        id: entry.id,
                        path: path.to_string_lossy().replace('\\', "/"),
                        content,
                    });
                    Ok(None)
                }
            }
        }

        /// What the selected member is, if it is a special one.
        pub fn selected(self) -> Option<Content> {
            self.members.into_iter().next().map(|member| member.content)
        }

        /// Creates the links once every file of `entries` is written, and returns those left
        /// out. `copy` writes the content of its first path under its second one.
        pub fn create<'a>(
            self,
            tree: &mut OwnedTree,
            entries: impl Iterator<Item = &'a Entry>,
            checkpoint: &dyn Fn() -> io::Result<()>,
            copy: &mut dyn FnMut(&mut OwnedTree, &str, &str) -> io::Result<()>,
        ) -> io::Result<Vec<Left>> {
            let Self {
                policy, members, ..
            } = self;
            if members.is_empty() {
                return Ok(Vec::new());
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
            let mut symbolic = Vec::new();
            // The folders of the links first, so that no link takes the name of one. Those of
            // the links left out too: the archive shows them, and they can be copied.
            for member in &members {
                checkpoint()?;
                let made = match member.content {
                    Content::Link(_) => policy == LinkPolicy::Create,
                    Content::SameAs { .. } => true,
                    _ => false,
                };
                let path = on_disk(&member.path);
                let Some(folder) = path.parent() else {
                    continue;
                };
                match tree.ensure_directory(folder) {
                    // A file of the archive bears the name: nothing is lost with the link.
                    Err(error)
                        if !made
                            && matches!(
                                error.kind(),
                                io::ErrorKind::AlreadyExists | io::ErrorKind::NotADirectory
                            ) => {}
                    created => created?,
                }
            }
            for Member { id, path, content } in members {
                checkpoint()?;
                let mut leave = |path, cause| left.push((id, path, cause));
                if names.is_folder(&path) {
                    leave(path, MemberLeft::NameTaken);
                    continue;
                }
                let copied = match content {
                    Content::Link(target) => {
                        symbolic.push((id, path, target));
                        continue;
                    }
                    Content::SameAs { copied, .. } => copied,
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
                    Some((_, Node::Link(Some(target)))) => {
                        let target = target.to_string();
                        symbolic.push((id, path, target));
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
                    created => created?,
                }
            }
            // The first refusal of the system holds for all of them.
            let mut refused = None;
            for (id, path, target) in symbolic {
                checkpoint()?;
                if policy != LinkPolicy::Create {
                    left.push((id, path, MemberLeft::NotCopied));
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
                let link = platform().relative_link(&text, directory);
                let created = tree.create_link(&on_disk(&path), &link);
                let Err(error) = created else {
                    checkpoint_for_tests(Stage::LinkCreated, &on_disk(&path), &root)?;
                    continue;
                };
                let cause = if error.kind() == io::ErrorKind::AlreadyExists {
                    MemberLeft::NameTaken
                } else if error.kind() == io::ErrorKind::InvalidFilename {
                    // Of this one only: a shorter one may be created.
                    MemberLeft::TooLong
                } else {
                    let text = error.to_string();
                    let cause = if text.contains(LINK_RIGHT_MISSING) {
                        MemberLeft::RightMissing
                    } else if text.contains(LINKS_NOT_HELD) {
                        MemberLeft::NotHeld
                    } else {
                        return Err(error);
                    };
                    *refused.insert(cause)
                };
                left.push((id, path, cause));
            }
            left.sort_by_key(|(id, ..)| *id);
            Ok(left
                .into_iter()
                .map(|(_, path, cause)| (path, cause))
                .collect())
        }
    }
}

#[cfg(test)]
#[path = "archive_links/tests/left_members.rs"]
mod tests;
