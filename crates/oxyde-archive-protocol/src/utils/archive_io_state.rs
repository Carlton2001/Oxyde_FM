//! Parent-side extraction admission. Check before interpreting any filesystem effect.
use super::archive_extras::MAX_EXTRAS;
use super::archive_io_protocol::{invalid, Entry, Frame, Limits, Message};
use super::archive_links::MAX_TARGETS;
use super::archive_security::relative_archive_path;
use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
use std::collections::{HashMap, HashSet};
use std::io;

fn exceeded(kind: ArchiveLimitKind, limit: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        ArchiveLimitFailure { kind, limit },
    )
}

pub const MAX_MANIFEST_NAMES: usize = 64 * 1024 * 1024;

/// Members with equal keys would be the same file once extracted: Windows
/// compares names without case, Linux does not (`Makefile` and `makefile`).
pub fn name_key(path: &std::path::Path) -> String {
    let key = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    }
}

pub struct ExtractionState {
    limits: Limits,
    selected: Option<std::path::PathBuf>,
    preflight: bool,
    sealed: bool,
    unverified: bool,
    finished: bool,
    entries: HashMap<u64, Entry>,
    names: HashSet<String>,
    completed: HashSet<u64>,
    active: Option<(u64, u64)>,
    name_bytes: usize,
    declared: u64,
    written: u64,
    /// The bytes of the links' targets, which the parent keeps in memory.
    targets: u64,
    /// Those of what it is told besides.
    extras: usize,
}

impl ExtractionState {
    pub fn new(limits: Limits, selected: Option<&str>, preflight: bool) -> io::Result<Self> {
        let selected = selected.map(relative_archive_path).transpose()?;
        if selected
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err(invalid());
        }
        Ok(Self {
            limits,
            selected,
            preflight,
            sealed: false,
            unverified: false,
            finished: false,
            entries: HashMap::new(),
            names: HashSet::new(),
            completed: HashSet::new(),
            active: None,
            name_bytes: 0,
            declared: 0,
            written: 0,
            targets: 0,
            extras: 0,
        })
    }

    /// Every member announced so far.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub fn entry(&self, id: u64) -> io::Result<&Entry> {
        self.entries.get(&id).ok_or_else(invalid)
    }

    /// Whether a member announced so far would be the same file as `name`.
    pub fn holds(&self, name: &str) -> bool {
        relative_archive_path(name).is_ok_and(|path| self.names.contains(&name_key(&path)))
    }

    /// This gate has no IO. A rejected transition can never create or publish a file.
    pub fn accept(&mut self, frame: &Frame) -> io::Result<()> {
        frame.validate()?;
        if self.finished {
            return Err(invalid());
        }
        match &frame.message {
            Message::Entry { entry } => {
                if self.sealed || self.active.is_some() || entry.id != self.entries.len() as u64 {
                    return Err(invalid());
                }
                if self.entries.len() as u64 >= self.limits.entries {
                    return Err(exceeded(ArchiveLimitKind::Entries, self.limits.entries));
                }
                entry.validate()?;
                let path = relative_archive_path(&entry.name)?;
                if path.components().count() as u64 > self.limits.depth {
                    return Err(exceeded(ArchiveLimitKind::Depth, self.limits.depth));
                }
                let key = name_key(&path);
                if self.names.contains(&key) {
                    return Err(invalid());
                }
                let name_bytes = self
                    .name_bytes
                    .checked_add(entry.name.len())
                    .filter(|n| *n <= MAX_MANIFEST_NAMES)
                    .ok_or_else(invalid)?;
                let selected = self
                    .selected
                    .as_ref()
                    .is_none_or(|selected| *selected == path);
                if selected && self.selected.is_some() && entry.directory {
                    return Err(invalid());
                }
                let declared = if selected {
                    self.declared
                        .checked_add(entry.size)
                        .filter(|n| *n <= self.limits.bytes)
                        .ok_or_else(|| exceeded(ArchiveLimitKind::Bytes, self.limits.bytes))?
                } else {
                    self.declared
                };
                let targets = self
                    .targets
                    .checked_add(entry.special.map_or(0, |_| entry.size))
                    .filter(|n| *n <= MAX_TARGETS as u64)
                    .ok_or_else(|| exceeded(ArchiveLimitKind::LinkTargets, MAX_TARGETS as u64))?;
                let extras = entry.extras.as_ref().map_or(0, |extras| extras.size());
                self.extras = Some(self.extras + extras)
                    .filter(|size| *size <= MAX_EXTRAS)
                    .ok_or_else(invalid)?;
                self.targets = targets;
                self.names.insert(key);
                self.entries.insert(entry.id, entry.clone());
                self.name_bytes = name_bytes;
                self.declared = declared;
            }
            Message::ManifestEnd => {
                if self.sealed || self.active.is_some() {
                    return Err(invalid());
                }
                if let Some(selected) = &self.selected {
                    if !self.entries.values().any(|entry| {
                        relative_archive_path(&entry.name).is_ok_and(|path| path == *selected)
                    }) {
                        return Err(invalid());
                    }
                }
                self.sealed = true;
            }
            Message::Begin { id } => {
                if (self.preflight && !self.sealed)
                    || self.active.is_some()
                    || self.completed.contains(id)
                {
                    return Err(invalid());
                }
                let entry = self.entry(*id)?;
                if let Some(selected) = &self.selected {
                    if relative_archive_path(&entry.name)? != *selected {
                        return Err(invalid());
                    }
                }
                self.active = Some((*id, 0));
            }
            Message::Chunk { id, offset } => {
                let Some((active, count)) = self.active else {
                    return Err(invalid());
                };
                let entry = self.entry(*id)?;
                if active != *id || count != *offset || entry.directory || frame.data.is_empty() {
                    return Err(invalid());
                }
                let count = count
                    .checked_add(frame.data.len() as u64)
                    .filter(|n| *n <= entry.size)
                    .ok_or_else(invalid)?;
                let written = self
                    .written
                    .checked_add(frame.data.len() as u64)
                    .filter(|n| *n <= self.limits.bytes)
                    .ok_or_else(|| exceeded(ArchiveLimitKind::Bytes, self.limits.bytes))?;
                self.active = Some((*id, count));
                self.written = written;
            }
            Message::End { id } => {
                let Some((active, count)) = self.active else {
                    return Err(invalid());
                };
                if active != *id || count != self.entry(*id)?.size {
                    return Err(invalid());
                }
                self.completed.insert(*id);
                self.active = None;
            }
            Message::Damaged { id } => {
                if (self.preflight && !self.sealed)
                    || self.selected.is_some()
                    || self.active.is_some_and(|(active, _)| active != *id)
                    || self.completed.contains(id)
                {
                    return Err(invalid());
                }
                self.entry(*id)?;
                self.completed.insert(*id);
                self.active = None;
            }
            Message::Unverified => {
                if !self.sealed || self.unverified || !self.whole() {
                    return Err(invalid());
                }
                self.unverified = true;
            }
            Message::Finished => {
                if (self.preflight && !self.sealed) || !self.whole() {
                    return Err(invalid());
                }
                self.finished = true;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    /// Whether every member announced, or the selected one, was sent.
    fn whole(&self) -> bool {
        let wanted = match self.selected {
            Some(_) => 1,
            None => self.entries.len(),
        };
        self.active.is_none() && self.completed.len() == wanted
    }

    /// Whether every member was announced and sent: only the end is to come.
    pub fn all_sent(&self) -> bool {
        self.sealed && self.active.is_none() && self.completed.len() == self.entries.len()
    }

    pub fn finished(&self) -> bool {
        self.finished
    }
    /// Whether the worker told that nothing proves what it sent.
    pub fn unverified(&self) -> bool {
        self.unverified
    }
    pub fn written(&self) -> u64 {
        self.written
    }
}

#[cfg(test)]
#[path = "archive_io_state/tests/names.rs"]
mod name_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn state(selected: Option<&str>, preflight: bool) -> ExtractionState {
        ExtractionState::new(
            Limits {
                entries: 3,
                bytes: 4,
                depth: 2,
                seconds: 1,
                decoded: 4,
            },
            selected,
            preflight,
        )
        .unwrap()
    }
    fn entry(id: u64, name: &str, size: u64) -> Frame {
        Frame::new(Message::Entry {
            entry: Entry {
                id,
                name: name.into(),
                directory: false,
                size,
                modified: None,
                created: None,
                accessed: None,
                special: None,
                mode: 0o644,
                extras: None,
            },
        })
    }
    fn accept(state: &mut ExtractionState, message: Message) {
        state.accept(&Frame::new(message)).unwrap();
    }

    #[test]
    fn preflight_gates_all_content_and_requires_a_complete_terminal_result() {
        let mut state = state(None, true);
        state.accept(&entry(0, "safe", 4)).unwrap();
        assert!(state.accept(&Frame::new(Message::Begin { id: 0 })).is_err());
        assert!(state.accept(&entry(1, "../late-danger", 0)).is_err());
        accept(&mut state, Message::ManifestEnd);
        assert!(state.accept(&Frame::new(Message::Finished)).is_err());
        accept(&mut state, Message::Begin { id: 0 });
        assert!(state.accept(&Frame::new(Message::End { id: 0 })).is_err());
        state
            .accept(&Frame::data(
                Message::Chunk { id: 0, offset: 0 },
                b"safe".to_vec(),
            ))
            .unwrap();
        accept(&mut state, Message::End { id: 0 });
        accept(&mut state, Message::Finished);
        assert_eq!(state.written(), 4);
        assert!(state.finished());
        assert!(state.accept(&Frame::new(Message::Finished)).is_err());
    }

    #[test]
    fn content_is_told_unverified_once_all_of_it_is_there_and_only_once() {
        let unverified = Frame::new(Message::Unverified);
        for selected in [None, Some("safe")] {
            let mut state = state(selected, selected.is_some());
            state.accept(&entry(0, "safe", 0)).unwrap();
            if selected.is_none() {
                accept(&mut state, Message::Begin { id: 0 });
                assert!(state.accept(&unverified).is_err());
                accept(&mut state, Message::End { id: 0 });
                // Other members may still be announced.
                assert!(state.accept(&unverified).is_err());
                accept(&mut state, Message::ManifestEnd);
            } else {
                accept(&mut state, Message::ManifestEnd);
                assert!(state.accept(&unverified).is_err());
                accept(&mut state, Message::Begin { id: 0 });
                accept(&mut state, Message::End { id: 0 });
            }
            assert!(!state.unverified());
            accept(&mut state, Message::Unverified);
            assert!(state.unverified() && !state.finished());
            assert!(state.accept(&unverified).is_err());
            accept(&mut state, Message::Finished);
            assert!(state.finished());
        }
    }

    #[test]
    fn selection_admits_large_neighbors_but_never_their_content() {
        let mut state = state(Some("docs/selected"), true);
        state.accept(&entry(0, "neighbor", u64::MAX)).unwrap();
        state.accept(&entry(1, "docs/selected", 0)).unwrap();
        accept(&mut state, Message::ManifestEnd);
        assert!(state.accept(&Frame::new(Message::Begin { id: 0 })).is_err());
        accept(&mut state, Message::Begin { id: 1 });
        accept(&mut state, Message::End { id: 1 });
        accept(&mut state, Message::Finished);
        assert!(state.finished());
    }

    #[test]
    fn duplicate_names_offsets_ids_and_budget_overflows_are_refused() {
        let mut state = state(None, false);
        state.accept(&entry(0, "docs/file", 4)).unwrap();
        for frame in [
            entry(1, "docs\\file", 0),
            entry(2, "foreign-id", 0),
            entry(1, "a/b/c", 0),
            entry(1, "extra", 1),
        ] {
            assert!(state.accept(&frame).is_err());
        }
        accept(&mut state, Message::Begin { id: 0 });
        for (id, offset, bytes) in [(1, 0, 1), (0, 1, 1), (0, 0, 5)] {
            assert!(state
                .accept(&Frame::data(Message::Chunk { id, offset }, vec![0; bytes]))
                .is_err());
        }
        state
            .accept(&Frame::data(
                Message::Chunk { id: 0, offset: 0 },
                vec![0; 4],
            ))
            .unwrap();
        accept(&mut state, Message::End { id: 0 });
        assert!(state.accept(&Frame::new(Message::Begin { id: 0 })).is_err());
        assert!(state
            .accept(&Frame::data(Message::Chunk { id: 0, offset: 4 }, vec![0]))
            .is_err());
        accept(&mut state, Message::Finished);
    }

    #[test]
    fn missing_selected_member_cannot_seal_the_manifest() {
        let mut state = state(Some("absent"), true);
        state.accept(&entry(0, "other", 0)).unwrap();
        assert!(state.accept(&Frame::new(Message::ManifestEnd)).is_err());
        assert!(state.accept(&Frame::new(Message::Finished)).is_err());
    }
}
