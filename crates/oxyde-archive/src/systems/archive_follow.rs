//! Where a member of an archive leads, links followed as its index gives them. A target the
//! index lacks, which 7-Zip and encrypted ZIP archives keep in the content, is read on its own.
use super::archive_links::Content;
use super::archive_owned_tree::OwnedTree;
use crate::models::error::ArchiveLinkIssue;
use crate::models::file_entry::FileEntry;
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use crate::utils::archive_links::{Node, Resolved, Tree};
use std::io;
use std::path::Path;

/// Targets read for one path: more would be links to links without end.
const READS: usize = 40;

/// The reads one action needs, together under the limits of a single one.
struct Reads<'a> {
    archive: &'a Path,
    target: &'a mut OwnedTree,
    /// Where a file is written in `target`.
    name: &'a str,
    budget: ArchiveBudget,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
    /// The end of the archive, damaged or missing, does not prove what was read.
    unverified: bool,
}

impl Reads<'_> {
    fn tree(&self) -> Result<Tree, String> {
        let archive = self.archive;
        let entries = crate::commands::archive::index_and_keep(archive, None, self.checkpoint)
            .map_err(|error| error.to_string())?;
        let relative = |entry: &FileEntry| {
            let path = Path::new(&entry.path).strip_prefix(archive).ok()?;
            Some((path.to_str()?.to_owned(), Node::of(entry)))
        };
        let members: Vec<_> = entries.iter().filter_map(relative).collect();
        Ok(Tree::new(
            members
                .iter()
                .map(|(path, node)| (path.as_str(), node.clone())),
        ))
    }

    /// Decodes the member `internal` alone. What it is when it is no file: nothing was
    /// written then.
    fn member(&mut self, internal: &str) -> Result<Option<Content>, String> {
        self.budget
            .checkpoint(self.checkpoint)
            .map_err(|e| e.to_string())?;
        let parents =
            super::path_parents::HeldParents::new(self.archive).map_err(|e| e.to_string())?;
        let source = parents
            .resolved_path(self.archive)
            .map_err(|e| e.to_string())?;
        let file = crate::platform::platform()
            .open_archive_source(&source, false)
            .map_err(|e| e.to_string())?;
        super::archive_io::decode(
            &source,
            file,
            self.target,
            Some(super::archive_io::Selected {
                member: internal,
                name: self.name,
                checkpoint: self.checkpoint,
            }),
            &self.budget,
            None,
            // The open cache keeps the file itself, for as long as programs use it.
            super::output_durability::Durability::Kept,
            super::archive_links::LinkPolicy::Tell,
        )
        .map(|decoded| {
            self.unverified |= decoded.unverified;
            decoded.selected
        })
        .map_err(|e| e.to_string())
    }

    /// Where the member `internal` leads. `known`: what it holds, when it was read. `read`
    /// tells the file written on the way: one whose data is no link.
    fn follow(
        &mut self,
        internal: &str,
        known: Option<&Content>,
        read: &mut Option<String>,
    ) -> Result<Resolved, String> {
        let mut tree = self.tree()?;
        if let Some(content @ (Content::Link(_) | Content::Unreadable)) = known {
            tree.learn(internal, content.node());
        }
        for _ in 0..READS {
            let link = match tree.resolve(internal) {
                Resolved::Unread(link) => link,
                place => return Ok(place),
            };
            // Each target alone: one read of every link would decode a solid archive whole.
            match self.member(&link)? {
                Some(content) => tree.learn(&link, content.node()),
                None => {
                    // Either the path ends there, or it leads nowhere: no other is written.
                    tree.learn(&link, Node::File(0));
                    *read = Some(link);
                }
            }
        }
        Ok(Resolved::Nowhere)
    }
}

/// Decodes in `target` the file that the member `internal` is, or that its links lead to,
/// under the name of `internal`: its extension says what opens it, as on a disk. Whether the
/// archive does not prove it.
pub(crate) fn decode_followed(
    archive: &Path,
    internal: &str,
    target: &mut OwnedTree,
    limits: ArchiveLimits,
) -> Result<bool, String> {
    let mut reads = Reads {
        archive,
        target,
        name: internal,
        budget: ArchiveBudget::new(limits),
        checkpoint: &|| Ok(()),
        unverified: false,
    };
    let Some(content) = reads.member(internal)? else {
        return Ok(reads.unverified);
    };
    if matches!(content, Content::Device) {
        return Err(ArchiveLinkIssue::Special.to_string());
    }
    let mut read = None;
    match reads.follow(internal, Some(&content), &mut read)? {
        Resolved::File(file) => {
            if read.as_ref() != Some(&file) && reads.member(&file)?.is_some() {
                return Err(ArchiveLinkIssue::Broken.to_string());
            }
            Ok(reads.unverified)
        }
        Resolved::Folder(_) => Err(ArchiveLinkIssue::Folder.to_string()),
        Resolved::Nowhere | Resolved::Unread(_) => Err(ArchiveLinkIssue::Broken.to_string()),
    }
}

/// Runs `read` with a private folder, removed at the end.
fn aside<T>(
    archive: &Path,
    checkpoint: &dyn Fn() -> io::Result<()>,
    read: impl FnOnce(&mut Reads<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let directory = crate::app_paths::temporary_dir().map_err(|e| e.to_string())?;
    let mut target = OwnedTree::temporary(&directory).map_err(|e| e.to_string())?;
    read(&mut Reads {
        archive,
        target: &mut target,
        name: "member",
        budget: ArchiveBudget::new(ArchiveLimits::OPEN_FILE),
        checkpoint,
        unverified: false,
    })
}

/// Where the path `internal` of `archive` leads, its last name included.
pub(crate) fn place(
    archive: &Path,
    internal: &str,
    checkpoint: &dyn Fn() -> io::Result<()>,
) -> Result<Resolved, String> {
    aside(archive, checkpoint, |reads| {
        reads.follow(internal, None, &mut None)
    })
}

/// The target of the link `internal`, whose index lacks it.
pub(crate) fn link_target(archive: &Path, internal: &str) -> Option<String> {
    match aside(archive, &|| Ok(()), |reads| reads.member(internal)) {
        Ok(Some(Content::Link(target))) => Some(target),
        _ => None,
    }
}
