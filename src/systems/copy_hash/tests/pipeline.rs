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
    let early = EarlyHash::start(file.as_file()).unwrap();
    assert_eq!(
        early.finish(content.len() as u64, &mut || Ok(())).unwrap(),
        Some(blake3::hash(&content).to_hex().to_string())
    );
    let early = EarlyHash::start(file.as_file()).unwrap();
    assert_eq!(early.finish(1, &mut || Ok(())).unwrap(), None);
    // Dropped unfinished: stopped and joined.
    drop(EarlyHash::start(file.as_file()).unwrap());
}

#[test]
fn a_small_output_starts_no_early_hash() {
    let (file, _) = file_of(1024);
    assert!(EarlyHash::start(file.as_file()).is_none());
}
