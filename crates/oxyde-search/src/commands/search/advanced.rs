//! Walk of an advanced search. Results leave in the order of the walk, whichever thread
//! reads the content: the result limit always keeps the same files.
use super::{
    content_pool::{with_content_pool, ContentPool},
    criteria::SearchParams,
    disk_turns::{Disks, MAX_READERS},
    file_contains_content, found_entry, search_archive,
    walk::{device, with_walk, Met, Seen, Step, Walk},
    AdvancedSearchOptions, ContentFile, Indexer, QuickSearchEvent, Stop,
};
use crate::{
    models::{FileEntry, FileStamp},
    utils::{archive::is_archive, visibility},
};
use std::{
    collections::VecDeque,
    fs::Metadata,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Arc,
    },
    time::{Instant, SystemTime},
};

/// Candidates taken past the oldest file still being read: enough to keep the threads busy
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
    path: PathBuf,
    link: bool,
    name: String,
    metadata: Metadata,
    hidden: bool,
    system: bool,
    /// `None` while its content is being read.
    matches: Option<std::io::Result<bool>>,
}

impl Search<'_> {
    pub(super) fn run(&self) -> Result<(), String> {
        self.run_on(&Disks::new(self.root))
    }

    fn run_on(&self, disks: &Disks) -> Result<(), String> {
        let Some(pattern) = &self.params.content else {
            return self.walk(disks, &|_| Ok(true), None);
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
                self.walk(disks, &matches, Some(pool))
            })
        } else {
            self.walk(disks, &matches, None)
        }
    }

    /// Reads contents in `pool`, or here, one after the other, without one.
    fn walk(
        &self,
        disks: &Disks,
        matches: &dyn Fn(&ContentFile) -> std::io::Result<bool>,
        pool: Option<&ContentPool>,
    ) -> Result<(), String> {
        // Judged in the threads of the walk, which share neither the indexer nor the sender.
        let judge = Judge {
            options: self.options,
            params: self.params,
            show_hidden: self.show_hidden,
            show_system: self.show_system,
        };
        with_walk(
            self.root,
            self.options.recursive,
            disks,
            self.cancellation,
            &|met| judge.see(met),
            |walk| self.publish_walk(walk, matches, pool),
        )
    }

    fn publish_walk(
        &self,
        walk: &mut Walk<'_, Candidate>,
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
        let root_device = std::fs::metadata(self.root).ok().as_ref().and_then(device);
        let mut walking = true;
        let mut candidates: VecDeque<Candidate> = VecDeque::new();
        // Index of the oldest candidate, among all those of the walk.
        let mut oldest = 0;
        loop {
            if self.cancellation.load(Ordering::Relaxed) {
                return Ok(());
            }
            if walking && candidates.len() < READ_AHEAD {
                match walk.next()? {
                    Step::Done => walking = false,
                    Step::Nothing => {}
                    Step::Item(mut candidate) => {
                        if candidate.matches.is_none() {
                            let file = ContentFile {
                                path: candidate.path.clone(),
                                link: candidate.link,
                                on_root_volume: device(&candidate.metadata) == root_device,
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
            if let Some(pool) = pool.filter(|_| !candidates.is_empty()) {
                // Nothing left to walk for now: the next step is an answer.
                let mut wait =
                    (!walking || candidates.len() >= READ_AHEAD) && candidates[0].matches.is_none();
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
            if !walking && candidates.is_empty() {
                let _ = results.finish();
                return Ok(());
            }
        }
    }
}

/// Tells which entries a search stops at, before their content is read.
struct Judge<'a> {
    options: &'a AdvancedSearchOptions,
    params: &'a SearchParams,
    show_hidden: bool,
    show_system: bool,
}

impl Judge<'_> {
    fn see(&self, met: &Met<'_>) -> Seen<Candidate> {
        // Where the name tells the visibility, a file whose name rules it out is not read.
        let left_out = Seen {
            item: None,
            enter: false,
        };
        let name = met.name();
        if !met.file_type().is_dir() {
            if let Some((hidden, system, _)) = met.flags_of_name(&name) {
                let shown =
                    visibility::is_visible(hidden, system, self.show_hidden, self.show_system);
                let archive = self.options.archives && is_archive(Path::new(&name));
                if !shown || !(archive || self.params.pattern.matches(&name)) {
                    return left_out;
                }
            }
        }
        // One metadata read per entry decides its visibility and describes it:
        // outside Windows, each read is a system call. A hidden folder is not entered.
        let Ok(metadata) = met.metadata() else {
            return left_out;
        };
        let (hidden, system, _) = met.flags(&metadata, &name);
        if !visibility::is_visible(hidden, system, self.show_hidden, self.show_system) {
            return left_out;
        }
        let modified = metadata
            .modified()
            .ok()
            .and_then(|date| date.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|date| date.as_millis() as u64);
        let matches =
            self.params
                .matches_metadata(&name, metadata.is_dir(), metadata.len(), modified);
        let stops = matches || searches_archive(self.options, Path::new(&name), &metadata);
        Seen {
            item: stops.then(|| Candidate {
                path: met.path(),
                link: met.file_type().is_symlink(),
                matches: (!matches || self.params.content.is_none()).then_some(Ok(matches)),
                name,
                metadata,
                hidden,
                system,
            }),
            enter: true,
        }
    }
}

fn searches_archive(options: &AdvancedSearchOptions, path: &Path, metadata: &Metadata) -> bool {
    options.archives && !metadata.is_dir() && is_archive(path)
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
        let path = candidate.path.as_path();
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
            let flags = (candidate.hidden, candidate.system, false);
            let cloud_status = self.cloud_status.as_ref();
            self.batch
                .push(found_entry(path, candidate.name, m, flags, cloud_status));
        }
        if searches_archive(self.search.options, path, m) {
            match search_archive(
                path,
                self.search.index,
                self.search.params,
                self.search.cancellation,
            ) {
                Ok(entries) if entries.is_empty() => {}
                Ok(entries) => {
                    if let Some(stamp) = FileStamp::for_entry(path, m) {
                        let path = path.to_path_buf();
                        self.send(QuickSearchEvent::ArchiveSearched { path, stamp })?;
                    }
                    self.batch.extend(entries);
                }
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
