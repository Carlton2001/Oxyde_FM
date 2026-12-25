use super::*;
use std::io::Write;
#[cfg(target_os = "linux")]
use std::os::unix::fs::FileExt;

/// Small, then large enough to be followed on a helper thread.
const LENGTHS: [usize; 2] = [70_000, (9 << 20) + 7];

fn file_of(content: &[u8]) -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(content).unwrap();
    file.flush().unwrap();
    file
}

/// A handle that writes nothing, as a copy holds its source.
fn held(file: tempfile::NamedTempFile) -> (File, tempfile::TempPath) {
    let path = file.into_temp_path();
    (File::open(&path).unwrap(), path)
}

fn hash_of(content: &[u8]) -> String {
    blake3::hash(content).to_hex().to_string()
}

/// An output read back with those bytes, apart from its source.
fn read_as(content: &[u8]) -> Verified {
    Verified {
        hash: hash_of(content),
        length: content.len() as u64,
        same_source: false,
    }
}

#[test]
fn an_identical_copy_gives_the_proof_its_source_can_be_removed_by() {
    for length in LENGTHS {
        let content = vec![5; length];
        let (source, _path) = held(file_of(&content));
        let output = file_of(&content);
        for compare in [Compare::Copy, Compare::Move] {
            let reading = Reading::start(Some(&source), compare).unwrap().unwrap();
            reading.advance(length as u64 / 2, length as u64);
            reading.advance(length as u64, length as u64);
            let read = reading
                .compare(output.as_file(), &read_as(&content), &mut || Ok(()))
                .unwrap()
                .unwrap();
            assert_eq!(read.hash, hash_of(&content));
            assert_eq!(read.state, State::of(&source).unwrap());
        }
    }
}

#[test]
fn a_copy_that_differs_from_a_source_nobody_wrote_is_refused() {
    for length in LENGTHS {
        let content = vec![5; length];
        let (source, _path) = held(file_of(&content));
        let mut damaged = content.clone();
        damaged[length / 2] ^= 1;
        let output = file_of(&damaged);
        let error = Reading::start(Some(&source), Compare::Copy)
            .unwrap()
            .unwrap()
            .compare(output.as_file(), &read_as(&damaged), &mut || Ok(()))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error
            .to_string()
            .contains(crate::models::error::COPY_DIFFERS_FROM_SOURCE));
    }
}

#[test]
fn a_small_copy_is_compared_while_it_is_read() {
    let content = vec![5; 70_000];
    let (source, _path) = held(file_of(&content));
    let compare = |output: &[u8]| {
        let output = file_of(output);
        let reading = Reading::start(Some(&source), Compare::Move)
            .unwrap()
            .unwrap();
        let beside = reading.beside(70_000).unwrap();
        let read = copy_hash::hash_beside(output.as_file(), Some(&beside), &mut || Ok(())).unwrap();
        reading.compare(output.as_file(), &read, &mut || Ok(()))
    };
    assert_eq!(compare(&content).unwrap().unwrap().hash, hash_of(&content));
    // Cut short, it gives the source's bytes as far as it goes.
    assert!(compare(&content[..60_000]).is_err());
    assert!(compare(&[]).is_err());
    let mut longer = content.clone();
    longer.push(5);
    assert!(compare(&longer).is_err());
    let mut damaged = content.clone();
    damaged[69_999] ^= 1;
    assert!(compare(&damaged).is_err());
}

#[test]
fn a_small_source_written_meanwhile_proves_nothing_even_with_the_same_bytes() {
    let content = vec![5; 70_000];
    let source = file_of(&content);
    let reader = File::open(source.path()).unwrap();
    let output = file_of(&content);
    let reading = Reading::start(Some(&reader), Compare::Copy)
        .unwrap()
        .unwrap();
    let beside = reading.beside(70_000).unwrap();
    let read = copy_hash::hash_beside(output.as_file(), Some(&beside), &mut || Ok(())).unwrap();
    assert!(read.same_source);
    source
        .as_file()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    assert!(reading
        .compare(output.as_file(), &read, &mut || Ok(()))
        .unwrap()
        .is_none());
}

#[test]
fn an_output_that_no_longer_reads_as_it_did_is_refused() {
    let content = vec![5; 70_000];
    let (source, _path) = held(file_of(&content));
    let output = file_of(&vec![6; 70_000]);
    // Its first read gave yet another content.
    assert!(Reading::start(Some(&source), Compare::Copy)
        .unwrap()
        .unwrap()
        .compare(output.as_file(), &read_as(b"unstable"), &mut || Ok(()))
        .is_err());
}

#[test]
fn a_source_written_during_its_copy_is_copied_but_proves_nothing() {
    let content = vec![5; 70_000];
    let source = file_of(&content);
    let reader = File::open(source.path()).unwrap();
    let output = file_of(&content);
    let reading = Reading::start(Some(&reader), Compare::Copy)
        .unwrap()
        .unwrap();
    source.as_file().set_len(80_000).unwrap();
    let read = reading
        .compare(output.as_file(), &read_as(&content), &mut || Ok(()))
        .unwrap();
    assert!(read.is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn a_program_still_writing_the_source_does_not_fail_its_copy() {
    let (source, path) = held(file_of(&vec![5; 70_000]));
    let output = file_of(&vec![6; 70_000]);
    let compare = || {
        Reading::start(Some(&source), Compare::Copy)
            .unwrap()
            .unwrap()
            .compare(output.as_file(), &read_as(&vec![6; 70_000]), &mut || Ok(()))
    };
    // Windows may date its writes only once it closes the file.
    let writer = File::options().write(true).open(&path).unwrap();
    assert!(compare().unwrap().is_none());
    drop(writer);
    assert!(compare().is_err());
}

#[test]
fn shared_blocks_prove_the_source_only_while_it_stays_unchanged() {
    let source = file_of(b"shared");
    let reader = File::open(source.path()).unwrap();
    let start = || {
        Reading::start(Some(&reader), Compare::Move)
            .unwrap()
            .unwrap()
    };
    assert_eq!(start().shared("hash").unwrap().unwrap().hash, "hash");
    let reading = start();
    source.as_file().set_len(1).unwrap();
    assert!(reading.shared("hash").unwrap().is_none());
}

#[test]
fn nothing_is_read_without_a_comparison() {
    let source = file_of(b"content");
    assert!(Reading::start(Some(source.as_file()), Compare::No)
        .unwrap()
        .is_none());
    assert!(Reading::start(None, Compare::Copy).unwrap().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn shared_blocks_need_no_hash_unless_a_file_moved_or_the_source_is_a_view() {
    let content = vec![5; LENGTHS[0]];
    let dated = |file: &File, source: &File| {
        let modified = source.metadata().unwrap().modified().unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
    };
    let source = file_of(&content);
    let output = file_of(&content);
    dated(output.as_file(), source.as_file());
    if FileStamp::of(source.as_file()).unwrap().is_none() {
        return;
    }
    let shared = |reading: &Reading<'_>| reading.shared_with(output.as_file()).unwrap();
    let start = |compare| {
        Reading::start(Some(source.as_file()), compare)
            .unwrap()
            .unwrap()
    };
    assert!(shared(&start(Compare::View)).is_none());
    let content = shared(&start(Compare::Move)).unwrap();
    assert_eq!(shared(&start(Compare::Copy)), Some(content));

    // The source, written during the copy.
    let reading = start(Compare::Copy);
    source.as_file().write_all(b"more").unwrap();
    dated(output.as_file(), source.as_file());
    assert!(shared(&reading).is_none());

    // The copy, written since it took the source's date.
    let output = file_of(&vec![5; LENGTHS[0] + 4]);
    dated(output.as_file(), source.as_file());
    let reading = start(Compare::Copy);
    assert!(reading.shared_with(output.as_file()).unwrap().is_some());
    output.as_file().write_all_at(b"x", 0).unwrap();
    assert!(reading.shared_with(output.as_file()).unwrap().is_none());
}
