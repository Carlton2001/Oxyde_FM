//! Walk of an advanced search. Results leave in the order of the walk, whichever thread
//! reads the content: the result limit always keeps the same files.
use super::{
    content_pool::{with_content_pool, ContentPool},
    criteria::SearchParams,
    disk_turns::{Disks, MAX_READERS},
    entry_metadata, file_contains_content, search_archive, AdvancedSearchOptions, ContentFile,
    Indexer, QuickSearchEvent, Stop,
};
use crate::{
    models::FileEntry,
    utils::{archive::is_archive, visibility},
};
use std::{
    collections::VecDeque,
    fs::Metadata,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Arc,
    },
    time::{Instant, SystemTime},
};

/// Entries walked past the oldest file still being read: enough to keep the threads busy
/// during one large file, for about 2 MiB of names and metadata.
const READ_AHEAD: usize = 4096;

pub(super) struct Search<'a> {
    pub(super) root: &'a Path,
    pub(super) options: &'a AdvancedSearchOptions,
    pub(super) params: &'a SearchParams,
    pub(super) limit: usize,
    pub(super) show_hidden: bool,
    pub(super) show_system: bool,
    pub(super) cancellation: &'a Arc<AtomicBool>,
    pub(super) index: &'a Indexer<'a>,
    pub(super) sender: &'a SyncSender<QuickSearchEvent>,
}

/// The search is over: cancelled, limited, or nobody listens any more.
struct Ended;

/// An entry whose name and metadata match, or an archive to search.
struct Candidate {
    entry: walkdir::DirEntry,
    name: String,
    metadata: Metadata,
    hidden: bool,
    system: bool,
    modified: Option<u64>,
    /// `None` while its content is being read.
    matches: Option<std::io::Result<bool>>,
}

impl Search<'_> {
    pub(super) fn run(&self) -> Result<(), String> {
        self.run_on(&Disks::new(self.root))
    }

    fn run_on(&self, disks: &Disks) -> Result<(), String> {
        let Some(pattern) = &self.params.content else {
            return self.walk(&|_| Ok(true), None);
        };
        // Set once this search needs no more content, unlike the caller's cancellation.
        let finished = AtomicBool::new(false);
        let stop = Stop {
            cancellation: self.cancellation,
            finished: &finished,
        };
        let matches = |file: &ContentFile| {
            file_contains_content(file, pattern, self.options.ignore_accents, stop, disks)
        };
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_READERS)
            .min(pattern.max_threads());
        if threads > 1 && disks.reads_several() {
            with_content_pool(threads, &finished, &matches, |pool| {
                self.walk(&matches, Some(pool))
            })
        } else {
            self.walk(&matches, None)
        }
    }

    /// Reads contents in `pool`, or here, one after the other, without one.
    fn walk(
        &self,
        matches: &dyn Fn(&ContentFile) -> std::io::Result<bool>,
        pool: Option<&ContentPool>,
    ) -> Result<(), String> {
        let mut results = Results {
            search: self,
            cloud_status: crate::platform::platform().cloud_status_probe(self.root),
            batch: Vec::new(),
            count: 0,
            flush: Instant::now(),
        };
        let mut attributes = visibility::WalkAttributes::default();
        let mut walker = Some(
            walkdir::WalkDir::new(self.root)
                .follow_links(false)
                .max_depth(if self.options.recursive {
                    usize::MAX
                } else {
                    1
                })
                .into_iter(),
        );
        let mut candidates: VecDeque<Candidate> = VecDeque::new();
        // Index of the oldest candidate, among all those of the walk.
        let mut oldest = 0;
        loop {
            if self.cancellation.load(Ordering::Relaxed) {
                return Ok(());
            }
            if let Some(entries) = walker.as_mut().filter(|_| candidates.len() < READ_AHEAD) {
                match entries.next() {
                    None => walker = None,
                    Some(Err(error)) if error.depth() == 0 => return Err(error.to_string()),
                    Some(Err(_)) => {}
                    Some(Ok(entry)) => {
                        let folder = entry.file_type().is_dir() && entry.depth() > 0;
                        match self.candidate(entry, &mut attributes) {
                            Entry::Hidden if folder => entries.skip_current_dir(),
                            Entry::Hidden | Entry::Other => {}
                            Entry::Candidate(mut candidate) => {
                                if candidate.matches.is_none() {
                                    let file = ContentFile {
                                        path: candidate.entry.path().to_path_buf(),
                                        link: candidate.entry.file_type().is_symlink(),
                                    };
                                    match pool {
                                        Some(pool) => pool.submit(oldest + candidates.len(), file),
                                        None => candidate.matches = Some(matches(&file)),
                                    }
                                }
                                candidates.push_back(candidate);
                            }
                        }
                    }
                }
            }
            if let Some(pool) = pool.filter(|_| !candidates.is_empty()) {
                // Nothing left to walk for now: the next step is an answer.
                let mut wait = (walker.is_none() || candidates.len() >= READ_AHEAD)
                    && candidates[0].matches.is_none();
                while let Some((index, matched)) = pool.answer(wait) {
                    candidates[index - oldest].matches = Some(matched);
                    wait = false;
                }
            }
            while candidates.front().is_some_and(|c| c.matches.is_some()) {
                let candidate = candidates.pop_front().unwrap();
                oldest += 1;
                if results.publish(candidate).is_err() {
                    return Ok(());
                }
            }
            if results.flush_when_due().is_err() {
                return Ok(());
            }
            if walker.is_none() && candidates.is_empty() {
                let _ = results.finish();
                return Ok(());
            }
        }
    }

    fn candidate(
        &self,
        entry: walkdir::DirEntry,
        attributes: &mut visibility::WalkAttributes,
    ) -> Entry {
        if entry.depth() == 0 {
            return Entry::Other;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Where the name tells the visibility, a file whose name rules it out is not read.
        if !entry.file_type().is_dir() {
            if let Some((hidden, system, _)) = attributes.of_name(path, &name) {
                let shown =
                    visibility::is_visible(hidden, system, self.show_hidden, self.show_system);
                let archive = self.options.archives && is_archive(path);
                if !shown || !(archive || self.params.pattern.matches(&name)) {
                    return Entry::Other;
                }
            }
        }
        // One metadata read per entry decides its visibility and describes it:
        // outside Windows, each read is a system call. A hidden folder is not entered.
        let Ok(metadata) = entry_metadata(&entry) else {
            return Entry::Hidden;
        };
        let (hidden, system, _) = attributes.of(path, &metadata, &name);
        if !visibility::is_visible(hidden, system, self.show_hidden, self.show_system) {
            return Entry::Hidden;
        }
        let modified = metadata
            .modified()
            .ok()
            .and_then(|date| date.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|date| date.as_millis() as u64);
        let matches =
            self.params
                .matches_metadata(&name, metadata.is_dir(), metadata.len(), modified);
        if !matches && !self.searches_archive(path, &metadata) {
            return Entry::Other;
        }
        Entry::Candidate(Candidate {
            matches: (!matches || self.params.content.is_none()).then_some(Ok(matches)),
            entry,
            name,
            metadata,
            hidden,
            system,
            modified,
        })
    }

    fn searches_archive(&self, path: &Path, metadata: &Metadata) -> bool {
        self.options.archives && !metadata.is_dir() && is_archive(path)
    }
}

// Matched as soon as it is returned: a box would cost an allocation for each candidate.
#[allow(clippy::large_enum_variant)]
enum Entry {
    /// Left out, and not entered when it is a folder.
    Hidden,
    /// Nothing to publish; a folder is entered.
    Other,
    Candidate(Candidate),
}

struct Results<'a> {
    search: &'a Search<'a>,
    cloud_status: Option<crate::platform::CloudStatusProbe>,
    batch: Vec<FileEntry>,
    count: usize,
    flush: Instant,
}

impl Results<'_> {
    fn send(&self, event: QuickSearchEvent) -> Result<(), Ended> {
        self.search.sender.send(event).map_err(|_| Ended)
    }

    fn cancelled(&self) -> bool {
        self.search.cancellation.load(Ordering::Relaxed)
    }

    fn publish(&mut self, candidate: Candidate) -> Result<(), Ended> {
        let path = candidate.entry.path();
        let matches = match candidate.matches {
            Some(Ok(matches)) => matches,
            _ if self.cancelled() => return Err(Ended),
            Some(Err(error)) => {
                log::warn!("Content search skipped {}: {error}", path.display());
                self.send(QuickSearchEvent::ContentSkipped {
                    path: path.to_string_lossy().into_owned(),
                    detail: error.to_string(),
                })?;
                false
            }
            None => false,
        };
        if self.cancelled() {
            return Err(Ended);
        }
        let m = &candidate.metadata;
        if matches {
            self.batch.push(
                FileEntry {
                    content_stamp: crate::models::FileStamp::for_entry(path, m),
                    created: m
                        .created()
                        .ok()
                        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .and_then(|duration| duration.as_millis().try_into().ok()),
                    name: candidate.name,
                    path: crate::utils::path_text::encode(path),
                    is_dir: m.is_dir(),
                    size: if m.is_dir() { 0 } else { m.len() },
                    modified: candidate.modified.unwrap_or_default(),
                    is_hidden: candidate.hidden,
                    is_system: candidate.system,
                    is_symlink: candidate.entry.file_type().is_symlink(),
                    mode: crate::models::file_entry::unix_mode(m),
                    is_cloud_placeholder: crate::models::file_entry::is_cloud_placeholder(m),
                    ..Default::default()
                }
                .with_cloud_status(self.cloud_status.as_ref().and_then(|probe| probe(path, m))),
            );
        }
        if self.search.searches_archive(path, m) {
            match search_archive(
                path,
                self.search.index,
                self.search.params,
                self.search.cancellation,
            ) {
                Ok(entries) => self.batch.extend(entries),
                Err(_) if self.cancelled() => return Err(Ended),
                Err(error) => {
                    log::warn!("Archive search skipped {}: {error}", path.display());
                    self.send(QuickSearchEvent::ArchiveSkipped {
                        path: path.to_string_lossy().into_owned(),
                        detail: error.to_string(),
                    })?;
                }
            }
        }
        self.flush_when_due()
    }

    /// Sends the batch when it is large or old enough, and ends the search at its limit.
    fn flush_when_due(&mut self) -> Result<(), Ended> {
        let limit = self.search.limit.max(1);
        let remaining = limit.saturating_sub(self.count);
        self.batch.truncate(remaining);
        if !self.batch.is_empty()
            && (self.batch.len() >= 100
                || self.flush.elapsed().as_millis() >= 100
                || self.batch.len() >= remaining)
        {
            self.count += self.batch.len();
            let batch = std::mem::take(&mut self.batch);
            self.send(QuickSearchEvent::Batch(batch))?;
            self.flush = Instant::now();
        }
        if self.count >= limit {
            let _ = self.send(QuickSearchEvent::Finished { limited: true });
            return Err(Ended);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(), Ended> {
        if !self.batch.is_empty() {
            let batch = std::mem::take(&mut self.batch);
            self.send(QuickSearchEvent::Batch(batch))?;
        }
        self.send(QuickSearchEvent::Finished { limited: false })
    }
}

#[cfg(test)]
#[path = "tests/parallel_content.rs"]
mod tests;
