use crate::models::FileEntry;

use crate::utils::archive::ArchiveFormat;
use glob::Pattern;
use regex::RegexBuilder;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::SystemTime;

mod advanced;
mod content;
mod content_pool;
mod criteria;
mod disk_turns;
mod utf16_text;
use content::{text_reader_contains_content, ContentPattern};
pub use criteria::ArchiveSearchLimitation;
use criteria::{SearchParams, SearchPattern};
#[cfg(feature = "test-support")]
pub use disk_turns::search_as_on_an_internal_ssd_for_tests;

/// Native quick search, independent of the legacy two-panel session.
pub enum QuickSearchEvent {
    Batch(Vec<FileEntry>),
    ArchiveSkipped { path: String, detail: String },
    ContentSkipped { path: String, detail: String },
    Finished { limited: bool },
    Failed(String),
}

impl QuickSearchEvent {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Finished { .. } | Self::Failed(_))
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AdvancedSearchOptions {
    pub query: String,
    pub regex: bool,
    pub content: String,
    pub content_regex: bool,
    pub recursive: bool,
    pub archives: bool,
    pub case_sensitive: bool,
    pub ignore_accents: bool,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub min_date: Option<u64>,
    pub max_date: Option<u64>,
}

impl AdvancedSearchOptions {
    pub fn validate(&self) -> Result<(), String> {
        self.pattern(&self.query, self.regex)?;
        if !self.regex && self.query.contains(['*', '?']) {
            Pattern::new(&self.query).map_err(|e| e.to_string())?;
        }
        self.pattern(&self.content, self.content_regex)?;
        if self.min_size.zip(self.max_size).is_some_and(|(a, b)| a > b)
            || self.min_date.zip(self.max_date).is_some_and(|(a, b)| a > b)
        {
            return Err("Minimum > maximum".into());
        }
        Ok(())
    }

    fn pattern(&self, query: &str, is_regex: bool) -> Result<SearchPattern, String> {
        let query = if self.ignore_accents {
            crate::utils::remove_accents(query)
        } else {
            query.into()
        };
        if is_regex {
            RegexBuilder::new(&query)
                .case_insensitive(!self.case_sensitive)
                .build()
                .map(|r| SearchPattern::Regex(r, self.ignore_accents))
                .map_err(|e| e.to_string())
        } else {
            Ok(SearchPattern::literal(
                query,
                self.case_sensitive,
                self.ignore_accents,
            ))
        }
    }
}

#[cfg(test)]
#[path = "../../../oxyde-integration-tests/tests/support/iso.rs"]
mod iso;
#[cfg(test)]
#[path = "../../../oxyde-integration-tests/tests/support/seven_block.rs"]
mod seven_block;

type Indexer<'a> = dyn Fn(
        &Path,
        &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<FileEntry>, crate::models::CommandError>
    + 'a;

/// Uses the native bounded result stream and confined archive index.
pub fn advanced_search(
    root: String,
    options: AdvancedSearchOptions,
    limit: usize,
    show_hidden: bool,
    show_system: bool,
    cancellation: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<QuickSearchEvent> {
    #[cfg(not(test))]
    let index = super::archive::index_archive_contents;
    #[cfg(test)]
    let index = test_indexer(options.archives);
    advanced_search_with_indexer(
        root,
        options,
        limit,
        show_hidden,
        show_system,
        cancellation,
        index,
    )
}

#[cfg(test)]
fn test_indexer(
    enabled: bool,
) -> impl Fn(
    &Path,
    &dyn Fn() -> std::io::Result<()>,
) -> Result<Vec<FileEntry>, crate::models::CommandError> {
    let workers = enabled.then(crate::platform::fixtures::ArchiveWorkers::from_env);
    move |path, checkpoint| {
        workers
            .as_ref()
            .expect("archive search disabled")
            .run(|| super::archive::index_archive_contents(path, checkpoint))
    }
}

fn advanced_search_with_indexer(
    root: String,
    options: AdvancedSearchOptions,
    limit: usize,
    show_hidden: bool,
    show_system: bool,
    cancellation: Arc<AtomicBool>,
    index: impl Fn(
            &Path,
            &dyn Fn() -> std::io::Result<()>,
        ) -> Result<Vec<FileEntry>, crate::models::CommandError>
        + Send
        + 'static,
) -> std::sync::mpsc::Receiver<QuickSearchEvent> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    thread::spawn(move || {
        let run = || -> Result<(), String> {
            options.validate()?;
            let pattern = if !options.regex && options.query.contains(['*', '?']) {
                let mut query = options.query.clone();
                if options.ignore_accents {
                    query = crate::utils::remove_accents(&query);
                }
                if !options.case_sensitive {
                    query = query.to_lowercase();
                }
                SearchPattern::Glob(
                    Pattern::new(&query).map_err(|e| e.to_string())?,
                    options.ignore_accents,
                    options.case_sensitive,
                )
            } else {
                options.pattern(&options.query, options.regex)?
            };
            let content = if options.content.trim().is_empty() {
                None
            } else {
                let query = if options.ignore_accents {
                    crate::utils::remove_accents(&options.content)
                } else {
                    options.content.clone()
                };
                let query = if options.content_regex {
                    query
                } else {
                    regex::escape(&query)
                };
                Some(ContentPattern::new(&query, options.case_sensitive)?)
            };
            let params = SearchParams {
                pattern,
                min_size: options.min_size,
                max_size: options.max_size,
                min_date: options.min_date,
                max_date: options.max_date,
                content,
            };
            advanced::Search {
                root: Path::new(&root),
                options: &options,
                params: &params,
                limit,
                show_hidden,
                show_system,
                cancellation: &cancellation,
                index: &index,
                sender: &sender,
            }
            .run()
        };
        if let Err(error) = run() {
            let _ = sender.send(QuickSearchEvent::Failed(error));
        }
    });
    receiver
}

/// The metadata of an entry of a walk. Outside Windows, each call is a system call.
fn entry_metadata(entry: &walkdir::DirEntry) -> walkdir::Result<std::fs::Metadata> {
    #[cfg(test)]
    METADATA_READS
        .lock()
        .unwrap()
        .push(entry.path().to_path_buf());
    entry.metadata()
}

/// The entries whose metadata the walks of the tests read.
#[cfg(test)]
static METADATA_READS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub fn quick_search(
    root: String,
    query: String,
    limit: usize,
    show_hidden: bool,
    show_system: bool,
    cancellation: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<QuickSearchEvent> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(8);
    thread::spawn(move || {
        let pattern = if query.contains('*') || query.contains('?') {
            match Pattern::new(&query.to_lowercase()) {
                Ok(pattern) => SearchPattern::Glob(pattern, false, false),
                Err(error) => {
                    let _ = sender.send(QuickSearchEvent::Failed(error.to_string()));
                    return;
                }
            }
        } else {
            SearchPattern::literal(query, false, false)
        };
        let attributes =
            std::cell::RefCell::new(crate::utils::visibility::WalkAttributes::default());
        let cloud_status = crate::platform::platform().cloud_status_probe(Path::new(&root));
        let walker = walkdir::WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                if cancellation.load(Ordering::Relaxed) {
                    return false;
                }
                if entry.depth() == 0 {
                    return true;
                }
                let name = entry.file_name().to_string_lossy();
                let mut attributes = attributes.borrow_mut();
                // Outside Windows, reading the metadata is a system call: a file whose name
                // decides its visibility is only read below, once it matches.
                let named = (!entry.file_type().is_dir())
                    .then(|| attributes.of_name(entry.path(), &name))
                    .flatten();
                let (hidden, system, _) = match named {
                    Some(named) => named,
                    None => {
                        let Ok(metadata) = entry_metadata(entry) else {
                            return false;
                        };
                        attributes.of(entry.path(), &metadata, &name)
                    }
                };
                crate::utils::visibility::is_visible(hidden, system, show_hidden, show_system)
            });
        let mut batch = Vec::new();
        let mut count = 0;
        let mut last_flush = std::time::Instant::now();
        for entry in walker {
            if cancellation.load(Ordering::Relaxed) {
                return;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) if error.depth() == 0 => {
                    let _ = sender.send(QuickSearchEvent::Failed(error.to_string()));
                    return;
                }
                Err(_) => continue,
            };
            if entry.depth() == 0 {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if pattern.matches(&name) {
                if let Ok(metadata) = entry_metadata(&entry) {
                    let (hidden, system, _) =
                        attributes.borrow_mut().of(entry.path(), &metadata, &name);
                    batch.push(
                        FileEntry {
                            content_stamp: crate::models::FileStamp::for_entry(
                                entry.path(),
                                &metadata,
                            ),
                            created: metadata
                                .created()
                                .ok()
                                .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                                .and_then(|duration| duration.as_millis().try_into().ok()),
                            name,
                            path: crate::utils::path_text::encode(entry.path()),
                            is_dir: metadata.is_dir(),
                            is_hidden: hidden,
                            is_system: system,
                            is_symlink: entry.file_type().is_symlink(),
                            mode: crate::models::file_entry::unix_mode(&metadata),
                            is_cloud_placeholder: crate::models::file_entry::is_cloud_placeholder(
                                &metadata,
                            ),
                            size: if metadata.is_dir() { 0 } else { metadata.len() },
                            modified: metadata
                                .modified()
                                .unwrap_or(SystemTime::UNIX_EPOCH)
                                .duration_since(SystemTime::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis() as u64,
                            ..FileEntry::default()
                        }
                        .with_cloud_status(
                            cloud_status
                                .as_ref()
                                .and_then(|probe| probe(entry.path(), &metadata)),
                        ),
                    );
                    count += 1;
                }
            }
            if !batch.is_empty()
                && (batch.len() >= 100
                    || last_flush.elapsed().as_millis() >= 100
                    || count >= limit.max(1))
            {
                if sender
                    .send(QuickSearchEvent::Batch(std::mem::take(&mut batch)))
                    .is_err()
                {
                    return;
                }
                last_flush = std::time::Instant::now();
            }
            if count >= limit.max(1) {
                let _ = sender.send(QuickSearchEvent::Finished { limited: true });
                return;
            }
        }
        if !batch.is_empty() && sender.send(QuickSearchEvent::Batch(batch)).is_err() {
            return;
        }
        let _ = sender.send(QuickSearchEvent::Finished { limited: false });
    });
    receiver
}

fn search_archive(
    archive_path: &std::path::Path,
    indexer: &Indexer<'_>,
    params: &SearchParams,
    cancellation: &Arc<AtomicBool>,
) -> Result<Vec<FileEntry>, crate::models::CommandError> {
    let mut results = Vec::new();
    let format = match ArchiveFormat::from_path(archive_path) {
        Some(f) => f,
        None => return Ok(results),
    };

    // Metadata-only workers cannot verify content or supply dates for every format.
    // Report the limitation instead of treating an unchecked criterion as a match.
    let limitation = if params.content.is_some() {
        Some(ArchiveSearchLimitation::ContentNotSearched)
    } else if params.has_date_filter()
        && matches!(format, ArchiveFormat::Iso | ArchiveFormat::SevenZip)
    {
        Some(ArchiveSearchLimitation::DatesUnavailable)
    } else {
        None
    };
    if let Some(reason) = limitation {
        return Err(crate::models::CommandError::ArchiveError(
            reason.message().into(),
        ));
    }

    let checkpoint = || {
        if cancellation.load(Ordering::Relaxed) {
            Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "cancelled",
            ))
        } else {
            Ok(())
        }
    };
    let index = indexer(archive_path, &checkpoint);
    for entry in index? {
        if checkpoint().is_err() {
            break;
        }
        let modified = (!matches!(format, ArchiveFormat::Iso | ArchiveFormat::SevenZip))
            .then_some(entry.modified);
        if !params.matches_metadata(&entry.name, entry.is_dir, entry.size, modified) {
            continue;
        }
        results.push(entry);
    }

    Ok(results)
}

#[cfg(test)]
fn search_in_archive(
    path: &std::path::Path,
    params: &SearchParams,
    cancellation: &Arc<AtomicBool>,
) -> Vec<FileEntry> {
    search_archive(path, &test_indexer(true), params, cancellation).unwrap_or_default()
}

#[cfg(test)]
#[path = "search/tests/archive_search_tests.rs"]
mod archive_search_tests;

fn is_office_doc(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    matches!(
        ext.as_str(),
        "docx"
            | "xlsx"
            | "pptx"
            | "docm"
            | "dotx"
            | "dotm"
            | "xltx"
            | "xltm"
            | "potx"
            | "potm"
            | "ppsx"
            | "ppsm"
            | "xlsm"
            | "pptm"
            | "odt"
            | "ods"
            | "odp"
            | "ott"
            | "ots"
            | "otp"
    )
}

/// A regular file and its first bytes, when they look like text: the file is opened
/// once, to tell text from binary and then to search it.
fn open_text(path: &std::path::Path) -> Option<(File, Vec<u8>)> {
    let mut file = crate::utils::open_regular::open_regular(path).ok()?;
    let mut start = vec![0u8; 1024];
    let read = file.read(&mut start).ok()?;
    start.truncate(read);
    // UTF-16 text holds zero bytes too: its byte order mark tells it apart.
    let binary = utf16_text::byte_order(&start).is_none() && start.contains(&0);
    (!binary).then_some((file, start))
}

/// Bound each blocking read and check cancellation before/after it. A regular
/// I/O error is used because read_to_string/read_line retry Interrupted errors.
struct ContentReader<'a, R> {
    inner: R,
    cancellation: &'a AtomicBool,
}

impl<R: Read> Read for ContentReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.cancellation.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Search cancelled"));
        }
        let length = buffer.len().min(64 * 1024);
        let read = self.inner.read(&mut buffer[..length])?;
        if self.cancellation.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Search cancelled"));
        }
        Ok(read)
    }
}

/// Ends content reads: the user cancels, or the search already has all its results.
#[derive(Clone, Copy)]
struct Stop<'a> {
    cancellation: &'a AtomicBool,
    finished: &'a AtomicBool,
}

impl Stop<'_> {
    fn requested(&self) -> bool {
        self.cancellation.load(Ordering::Relaxed) || self.finished.load(Ordering::Relaxed)
    }
}

/// Fails the next read once the search has ended. The cancellation is checked further on.
struct UntilFinished<'a, R> {
    inner: R,
    finished: &'a AtomicBool,
}

impl<R: Read> Read for UntilFinished<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.finished.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Search finished"));
        }
        self.inner.read(buffer)
    }
}

/// A file of the walk whose content is searched.
struct ContentFile {
    path: PathBuf,
    /// A symbolic link: its content is its target's, maybe on another disk.
    link: bool,
}

/// The file holding the content of `link`, `None` when it has none.
fn link_target(link: &Path) -> std::io::Result<Option<PathBuf>> {
    match std::fs::canonicalize(link) {
        Ok(target) => Ok(Some(target)),
        // A broken or looping link has no content; a target that exists was not searched.
        Err(error) => std::fs::metadata(link).map_or(Ok(None), |_| Err(error)),
    }
}

/// A file that must not be opened: its content is not on this disk and reading it would
/// download it (OneDrive Files On-Demand, offline files), or it became a link since the
/// walk and its target was not examined.
fn is_left_out(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.file_type().is_symlink()
            || crate::models::file_entry::is_cloud_placeholder(&metadata)
    })
}

/// Nothing is read before the turn of the file on its disk.
fn file_contains_content(
    file: &ContentFile,
    pattern: &ContentPattern,
    ignore_accents: bool,
    stop: Stop<'_>,
    disks: &disk_turns::Disks,
) -> std::io::Result<bool> {
    let cancelled = || stop.requested();
    if cancelled() {
        return Ok(false);
    }
    let target = if file.link {
        match link_target(&file.path)? {
            Some(target) => Some(target),
            None => return Ok(false),
        }
    } else {
        None
    };
    let path = target.as_deref().unwrap_or(&file.path);
    let disk = if file.link {
        disks.disk_of_target(path)
    } else {
        disks.disk_of_file(path)
    };
    let office = is_office_doc(&file.path);
    let read = || {
        if is_left_out(path) {
            return Ok(false);
        }
        if !office {
            return Ok(open_text(path).is_some_and(|(file, start)| {
                let file = UntilFinished {
                    inner: file,
                    finished: stop.finished,
                };
                text_contains_content(file, start, pattern, ignore_accents, stop.cancellation)
            }));
        }
        // The name of the link tells the format; its target may have another one.
        let text = crate::platform::platform().office_search_text(&file.path, &|| {
            if cancelled() {
                Err(std::io::ErrorKind::Interrupted.into())
            } else {
                Ok(())
            }
        })?;
        Ok(text_reader_contains_content(
            std::io::Cursor::new(text),
            pattern,
            ignore_accents,
            stop.cancellation,
        ))
    };
    disk_turns::with_turn(disk, office, &cancelled, read).unwrap_or(Ok(false))
}

/// Searches a file opened by [`open_text`], its first bytes already read.
fn text_contains_content(
    file: impl Read,
    start: Vec<u8>,
    pattern: &ContentPattern,
    ignore_accents: bool,
    cancellation: &AtomicBool,
) -> bool {
    let utf16 = utf16_text::byte_order(&start);
    let reader = std::io::Cursor::new(start).chain(file);
    match utf16 {
        Some(big_endian) => text_reader_contains_content(
            utf16_text::Utf16Reader::new(reader, big_endian),
            pattern,
            ignore_accents,
            cancellation,
        ),
        None => text_reader_contains_content(reader, pattern, ignore_accents, cancellation),
    }
}

#[cfg(test)]
#[path = "search/tests/content_tests.rs"]
mod content_tests;

#[cfg(test)]
#[path = "search/tests/utf16_tests.rs"]
mod utf16_tests;

#[cfg(test)]
#[path = "search/tests/quick_search_tests.rs"]
mod quick_search_tests;

#[cfg(test)]
#[path = "search/tests/criteria_tests.rs"]
mod criteria_tests;

#[cfg(test)]
#[path = "search/tests/visibility_tests.rs"]
mod visibility_tests;

#[cfg(test)]
#[path = "search/tests/content_stamps.rs"]
mod content_stamp_tests;
