use crate::models::FileEntry;

use crate::utils::archive::ArchiveFormat;
use glob::{Pattern, PatternError};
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
pub(super) mod disk_turns;
mod found;
mod utf16_text;
mod walk;
use content::{text_reader_contains_content, ContentPattern};
pub use criteria::ArchiveSearchLimitation;
use criteria::{SearchParams, SearchPattern};
#[cfg(feature = "test-support")]
pub use disk_turns::search_as_on_an_internal_ssd_for_tests;
pub use found::read_again;

/// Batches a search may have ready for the interface, which takes them every 100 ms. Eight
/// of them held back a search with many results, its walk waiting most of the time.
const BATCHES: usize = 128;

/// The pattern of a text where only `*` and `?` stand for something else: a bracket, common in
/// the names of films and songs, is one.
pub fn wildcards(text: &str) -> Result<Pattern, PatternError> {
    let text = text.replace('[', "[[]");
    // `**` is refused but between separators. Elsewhere it means no more than one `*`.
    Pattern::new(&text).or_else(|_| {
        let mut single = text;
        while single.contains("**") {
            single = single.replace("**", "*");
        }
        Pattern::new(&single)
    })
}

/// Native quick search, independent of the legacy two-panel session.
pub enum QuickSearchEvent {
    Batch(Vec<FileEntry>),
    /// Some of the next entries are in this archive, as it was when it was read.
    ArchiveSearched {
        path: PathBuf,
        stamp: crate::models::FileStamp,
    },
    ArchiveSkipped {
        path: String,
        detail: String,
    },
    ContentSkipped {
        path: String,
        detail: String,
    },
    Finished {
        limited: bool,
    },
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
            wildcards(&self.query).map_err(|e| e.to_string())?;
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
    let (sender, receiver) = std::sync::mpsc::sync_channel(BATCHES);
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
                    wildcards(&query).map_err(|e| e.to_string())?,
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

/// The entries whose metadata the walks of the tests read.
#[cfg(test)]
static METADATA_READS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// An entry as a search lists it. `flags` tell whether it is hidden, then a system one.
fn found_entry(
    path: &Path,
    name: String,
    metadata: &std::fs::Metadata,
    (hidden, system, _): (bool, bool, bool),
    cloud_status: Option<&crate::platform::CloudStatusProbe>,
) -> FileEntry {
    let milliseconds = |time: SystemTime| {
        let elapsed = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        u64::try_from(elapsed.as_millis()).ok()
    };
    FileEntry {
        content_stamp: crate::models::FileStamp::for_entry(path, metadata),
        created: metadata.created().ok().and_then(milliseconds),
        name,
        path: crate::utils::path_text::encode(path),
        is_dir: metadata.is_dir(),
        is_hidden: hidden,
        is_system: system,
        is_symlink: metadata.file_type().is_symlink(),
        mode: crate::models::file_entry::unix_mode(metadata),
        is_cloud_placeholder: crate::models::file_entry::is_cloud_placeholder(metadata),
        size: if metadata.is_dir() { 0 } else { metadata.len() },
        modified: metadata
            .modified()
            .ok()
            .and_then(milliseconds)
            .unwrap_or_default(),
        ..FileEntry::default()
    }
    .with_cloud_status(cloud_status.and_then(|probe| probe(path, metadata)))
}

/// Names under `root`, whatever their case.
pub fn quick_search(
    root: String,
    query: String,
    limit: usize,
    show_hidden: bool,
    show_system: bool,
    cancellation: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<QuickSearchEvent> {
    let options = AdvancedSearchOptions {
        query,
        recursive: true,
        ..Default::default()
    };
    advanced_search(root, options, limit, show_hidden, show_system, cancellation)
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
    } else if params.has_date_filter() && format == ArchiveFormat::Iso {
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
        let modified = match format {
            ArchiveFormat::Iso => None,
            // A 7z member may have no date: no range holds it.
            ArchiveFormat::SevenZip => Some(entry.modified).filter(|date| *date != 0),
            _ => Some(entry.modified),
        };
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
    /// Whether it is on the volume of the searched folder, as far as its metadata tell.
    on_root_volume: bool,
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
    } else if file.on_root_volume {
        disks.disk_of_root()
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
    mut start: Vec<u8>,
    pattern: &ContentPattern,
    ignore_accents: bool,
    cancellation: &AtomicBool,
) -> bool {
    let utf16 = utf16_text::byte_order(&start);
    // The text begins after the mark, which the UTF-16 reader leaves out too.
    if start.starts_with("\u{feff}".as_bytes()) {
        start.drain(.."\u{feff}".len());
    }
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
