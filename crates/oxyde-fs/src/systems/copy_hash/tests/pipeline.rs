use super::*;
use std::io::Write;

fn file_of(length: usize) -> (tempfile::NamedTempFile, Vec<u8>) {
    let content: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&content).unwrap();
    file.flush().unwrap();
    (file, content)
}

#[test]
fn small_and_pipelined_hashes_cover_the_whole_file() {
    // Below the pipeline, then a partial last block above it.
    for length in [0, 300 << 10, (PIPELINE_MIN as usize) + (BLOCK * 2) + 12_345] {
        let (file, content) = file_of(length);
        let mut checks = 0;
        let (hash, hashed) = hash(file.as_file(), &mut || {
            checks += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(hash, blake3::hash(&content).to_hex().to_string());
        assert_eq!(hashed, length as u64);
        assert!(checks >= 1);
    }
}

#[test]
fn a_refused_check_stops_the_pipelined_hash() {
    let (file, _) = file_of(PIPELINE_MIN as usize + BLOCK * 8);
    let mut checks = 0;
    let error = hash(file.as_file(), &mut || {
        checks += 1;
        if checks == 3 {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(checks, 3);
}

#[cfg(target_os = "windows")]
#[test]
fn an_early_hash_is_kept_only_for_the_length_it_covered() {
    let (file, content) = file_of(PIPELINE_MIN as usize + 5);
    let size = content.len() as u64;
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    assert_eq!(
        early
            .finish(size, &mut || Ok(()))
            .unwrap()
            .map(|read| read.hash),
        Some(blake3::hash(&content).to_hex().to_string())
    );
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    assert!(early.finish(1, &mut || Ok(())).unwrap().is_none());
    // Dropped while waiting for bytes: stopped and joined.
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    early.advance(BLOCK as u64 / 2, false);
    drop(early);
}

#[cfg(target_os = "windows")]
#[test]
fn an_early_hash_reads_only_the_bytes_reported_written() {
    // The file holds the final bytes past what is reported; the hash must wait.
    let (file, content) = file_of(PIPELINE_MIN as usize + BLOCK * 2 + 77);
    let size = content.len() as u64;
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    let mut reported = 0;
    while reported < size {
        reported = (reported + 3 * BLOCK as u64 / 2 + 1).min(size);
        early.advance(reported, reported == size);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        early
            .finish(size, &mut || Ok(()))
            .unwrap()
            .map(|read| read.hash),
        Some(blake3::hash(&content).to_hex().to_string())
    );
}

#[test]
fn hashed_bytes_count_as_verified_for_the_thread_operation() {
    let (file, content) = file_of(PIPELINE_MIN as usize + BLOCK + 9);
    let stages = Arc::new(CopyStages::default());
    let _scope = copy_stages::Scope::enter(Some(stages.clone()));
    hash(file.as_file(), &mut || Ok(())).unwrap();
    assert_eq!(stages.verified(), content.len() as u64);
}

#[cfg(target_os = "windows")]
#[test]
fn an_early_hash_counts_its_bytes_only_when_kept() {
    let (file, content) = file_of(PIPELINE_MIN as usize + 5);
    let size = content.len() as u64;
    let stages = Arc::new(CopyStages::default());
    let _scope = copy_stages::Scope::enter(Some(stages.clone()));
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    assert!(early.finish(size, &mut || Ok(())).unwrap().is_some());
    assert_eq!(stages.verified(), size);
    // Covering another length, it is hashed again: its bytes are withdrawn.
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    assert!(early.finish(1, &mut || Ok(())).unwrap().is_none());
    assert_eq!(stages.verified(), size);
    let early = EarlyHash::start(file.as_file(), size).unwrap();
    early.advance(size, true);
    drop(early);
    assert_eq!(stages.verified(), size);
}

#[test]
fn written_bounds_reads_until_the_stream_is_whole() {
    let written = Written::default();
    written.update(|progress| {
        progress.bytes = 10;
    });
    assert_eq!(written.past(4), Some(6));
    written.update(|progress| progress.whole = true);
    assert_eq!(written.past(10), Some(u64::MAX));
    written.update(|progress| progress.stopped = true);
    assert_eq!(written.past(0), None);
}

#[test]
fn an_output_is_followed_only_once_its_rate_is_known_and_fast() {
    for (follow, whole, expected) in [
        (Some(true), false, true),
        (Some(false), false, false),
        // Over before its rate was known: read at rest.
        (None, true, false),
    ] {
        let written = Written::default();
        written.update(|progress| (progress.follow, progress.whole) = (follow, whole));
        assert_eq!(written.follows(), Some(expected));
    }
}

/// Reads the source behind a copy reported in steps, the last bytes once it is over.
#[test]
fn a_source_read_behind_its_copy_is_hashed_whole() {
    let (file, content) = file_of(PIPELINE_MIN as usize * 3 + 77);
    let size = content.len() as u64;
    let beside = Beside {
        source: file.as_file(),
        counted: false,
    };
    for steps in [1, 2, 7] {
        let reading = EarlyHash::source(&beside, size).unwrap();
        for step in 1..steps {
            reading.advance(size * step / steps, false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let read = reading.finish(size, &mut || Ok(())).unwrap().unwrap();
        assert_eq!(read.hash, blake3::hash(&content).to_hex().to_string());
        assert_eq!(read.length, size);
    }
}

#[test]
fn an_output_is_compared_with_its_source_while_it_is_hashed() {
    for length in [
        0,
        5,
        SMALL_BLOCK,
        SMALL_BLOCK * 3 + 7,
        PIPELINE_MIN as usize + 9,
    ] {
        let (output, content) = file_of(length);
        let hash = blake3::hash(&content).to_hex().to_string();
        let compared = |source: &File, counted| {
            let stages = Arc::new(CopyStages::default());
            let _scope = copy_stages::Scope::enter(Some(stages.clone()));
            let beside = Beside { source, counted };
            let read = hash_beside(output.as_file(), Some(&beside), &mut || Ok(())).unwrap();
            assert_eq!((&read.hash, read.length), (&hash, length as u64));
            (read.same_source, stages.verified())
        };
        let (source, _) = file_of(length);
        assert_eq!(compared(source.as_file(), false), (true, length as u64));
        assert_eq!(compared(source.as_file(), true), (true, length as u64 * 2));
        // Longer: the same over the output's length, which the caller checks.
        let (longer, _) = file_of(length + 1);
        assert!(compared(longer.as_file(), false).0);
        if length > 0 {
            let (shorter, _) = file_of(length - 1);
            assert!(!compared(shorter.as_file(), false).0);
            for damaged in [0, length / 2, length - 1] {
                let mut other = content.clone();
                other[damaged] ^= 1;
                let mut source = tempfile::NamedTempFile::new().unwrap();
                source.write_all(&other).unwrap();
                assert!(!compared(source.as_file(), false).0);
            }
        }
    }
}

#[test]
fn a_small_output_starts_no_early_hash() {
    let (file, _) = file_of(1024);
    assert!(EarlyHash::start(file.as_file(), 1024).is_none());
}
