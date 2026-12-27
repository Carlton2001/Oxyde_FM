//! Times the production searches: contents on a generated corpus, names in any folder.
//!
//! `generate <folder>` writes the corpus in a new folder; `run <folder> [rounds]`
//! searches each part of it. The fingerprint covers the results and their order: two builds
//! that search alike print the same one. Office documents need `oxyde-image-worker` next to
//! the running executable, otherwise they count as skipped.
//!
//! `names <folder> <query> [rounds]` only reads: it lists the names of an existing folder,
//! best a large one, with the results taken at once and then as the interface takes them.
use oxyde_search::commands::search::{
    advanced_search, quick_search, AdvancedSearchOptions, QuickSearchEvent,
};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

const WORDS: [&str; 12] = [
    "alpha", "river", "stone", "window", "folder", "search", "native", "record", "summary",
    "Résumé", "report", "value",
];

/// Small deterministic generator: every run writes the same corpus.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    fn text(&mut self, output: &mut impl Write, size: u64) -> io::Result<()> {
        let mut written = 0;
        while written < size {
            let word = WORDS[self.below(WORDS.len() as u64) as usize];
            let end = if self.below(12) == 0 { "\n" } else { " " };
            write!(output, "{word}{end}")?;
            written += word.len() as u64 + 1;
        }
        Ok(())
    }
}

fn package(path: &Path, member: &str, content: &[u8]) -> io::Result<()> {
    let mut writer = zip::ZipWriter::new(File::create(path)?);
    writer.start_file(member, zip::write::SimpleFileOptions::default())?;
    writer.write_all(content)?;
    writer.finish()?;
    Ok(())
}

fn generate(root: &Path) -> io::Result<()> {
    // Refuses an existing folder: nothing of the user's is ever overwritten.
    fs::create_dir(root)?;
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for folder in 0..200 {
        let folder = root.join(format!("small/{folder:03}"));
        fs::create_dir_all(&folder)?;
        for file in 0..100 {
            let mut output = BufWriter::new(File::create(folder.join(format!("{file:03}.txt")))?);
            let size = 512 + random.below(16 * 1024);
            random.text(&mut output, size)?;
            if random.below(50) == 0 {
                output.write_all(b"\nCOMMON_MARKER\n")?;
            }
            output.flush()?;
        }
    }
    for part in ["large", "office", "archives"] {
        fs::create_dir(root.join(part))?;
    }
    for file in 0..6 {
        let path = root.join(format!("large/{file}.log"));
        let mut output = BufWriter::new(File::create(path)?);
        random.text(&mut output, 64 * 1024 * 1024)?;
        output.flush()?;
    }
    for file in 0..30 {
        let mut text = Vec::new();
        random.text(&mut text, 64 * 1024)?;
        let marker = if file % 10 == 0 { "COMMON_MARKER" } else { "" };
        let text = format!(
            "<w:p><w:r><w:t>{} {marker}</w:t></w:r></w:p>",
            String::from_utf8_lossy(&text)
        );
        package(
            &root.join(format!("office/{file:02}.docx")),
            "word/document.xml",
            text.as_bytes(),
        )?;
        package(
            &root.join(format!("archives/{file:02}.zip")),
            "member.txt",
            text.as_bytes(),
        )?;
    }
    Ok(())
}

fn search(root: &Path, content: &str, limit: usize) -> (usize, usize, u64, f64, f64) {
    let started = Instant::now();
    let events = advanced_search(
        root.to_string_lossy().into_owned(),
        AdvancedSearchOptions {
            content: content.into(),
            recursive: true,
            archives: true,
            case_sensitive: true,
            ..Default::default()
        },
        limit,
        true,
        true,
        Arc::new(AtomicBool::new(false)),
    );
    let (mut matches, mut skipped, mut first) = (0, 0, f64::NAN);
    // Batches leave on a timer: only the order inside each kind of event is fixed.
    let (mut fingerprint, mut warnings) = (blake3::Hasher::new(), blake3::Hasher::new());
    for event in events {
        match event {
            QuickSearchEvent::Batch(batch) => {
                if matches == 0 {
                    first = started.elapsed().as_secs_f64();
                }
                matches += batch.len();
                for file in batch {
                    fingerprint.update(file.path.as_bytes());
                }
            }
            QuickSearchEvent::ArchiveSkipped { path, .. }
            | QuickSearchEvent::ContentSkipped { path, .. } => {
                skipped += 1;
                warnings.update(path.as_bytes());
            }
            QuickSearchEvent::ArchiveSearched { .. } => {}
            QuickSearchEvent::Finished { .. } => {}
            QuickSearchEvent::Failed(error) => panic!("{error}"),
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    fingerprint.update(warnings.finalize().as_bytes());
    let fingerprint = fingerprint.finalize();
    let fingerprint = u64::from_le_bytes(fingerprint.as_bytes()[..8].try_into().unwrap());
    (matches, skipped, fingerprint, first, elapsed)
}

/// Matches, fingerprint, and seconds until the first and the last of them.
fn search_names(root: &str, query: &str, as_interface: bool) -> (usize, u64, f64, f64) {
    let started = Instant::now();
    let events = quick_search(
        root.into(),
        query.into(),
        100_000,
        true,
        true,
        Arc::new(AtomicBool::new(false)),
    );
    let (mut matches, mut first, mut done) = (0, f64::NAN, false);
    let mut fingerprint = blake3::Hasher::new();
    let mut pace = Duration::from_millis(20);
    while !done {
        let batch: Vec<_> = if as_interface {
            std::thread::sleep(pace);
            events.try_iter().take(256).collect()
        } else {
            events.recv().into_iter().collect()
        };
        for event in batch {
            done |= event.is_terminal();
            if let QuickSearchEvent::Batch(batch) = event {
                if matches == 0 {
                    first = started.elapsed().as_secs_f64();
                    pace = Duration::from_millis(100);
                }
                matches += batch.len();
                for file in batch {
                    fingerprint.update(file.path.as_bytes());
                }
            }
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let fingerprint = fingerprint.finalize();
    let fingerprint = u64::from_le_bytes(fingerprint.as_bytes()[..8].try_into().unwrap());
    (matches, fingerprint, first, elapsed)
}

fn main() -> io::Result<()> {
    #[cfg(windows)]
    oxyde_platform_windows::platform::install();
    #[cfg(target_os = "linux")]
    oxyde_platform_linux::platform::install();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (mode, root) = match arguments.as_slice() {
        [mode, root, ..] => (mode.as_str(), Path::new(root)),
        _ => ("", Path::new("")),
    };
    match mode {
        "generate" => generate(root),
        "run" => {
            let rounds = arguments
                .get(2)
                .and_then(|rounds| rounds.parse().ok())
                .unwrap_or(3);
            println!("part,content,limit,matches,skipped,fingerprint,first_s,elapsed_s");
            for _ in 0..rounds {
                for (part, content, limit) in [
                    ("small", "ABSENT_MARKER", 100_000),
                    ("small", "COMMON_MARKER", 100_000),
                    ("small", "COMMON_MARKER", 50),
                    ("large", "ABSENT_MARKER", 100_000),
                    ("office", "COMMON_MARKER", 100_000),
                    ("", "COMMON_MARKER", 100_000),
                ] {
                    let folder = root.join(part);
                    let (matches, skipped, fingerprint, first, elapsed) =
                        search(&folder, content, limit);
                    let part = if part.is_empty() { "all" } else { part };
                    println!(
                        "{part},{content},{limit},{matches},{skipped},{fingerprint:016x},{first:.3},{elapsed:.3}"
                    );
                }
            }
            Ok(())
        }
        "names" => {
            let query = arguments.get(2).map_or("", String::as_str);
            let rounds = arguments
                .get(3)
                .and_then(|rounds| rounds.parse().ok())
                .unwrap_or(3);
            println!("results,matches,fingerprint,first_s,elapsed_s");
            for _ in 0..rounds {
                for (taken, as_interface) in [("at once", false), ("as shown", true)] {
                    let (matches, fingerprint, first, elapsed) =
                        search_names(&arguments[1], query, as_interface);
                    println!("{taken},{matches},{fingerprint:016x},{first:.3},{elapsed:.3}");
                }
            }
            Ok(())
        }
        _ => Err(io::Error::other(
            "Usage: generate <new folder> | run <folder> [rounds] | names <folder> <query> [rounds]",
        )),
    }
}
