use super::*;
use std::fs;
use std::io::{Read, Seek};

fn hash_of(content: &[u8]) -> CopiedContent {
    CopiedContent::Hash(blake3::hash(content).to_hex().to_string())
}

fn copied(
    content: &[u8],
    shared_output: bool,
) -> (tempfile::TempDir, std::path::PathBuf, CopiedFile) {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::write(&source, content).unwrap();
    let parents = super::super::path_parents::HeldParents::new(&destination).unwrap();
    let output = copy_with_parents_observed(
        &source,
        &destination,
        false,
        None,
        None,
        parents,
        &mut |_| Ok(()),
        None,
        shared_output,
        Compare::Copy,
    )
    .unwrap();
    (root, destination, output)
}

#[test]
fn a_copy_is_verified_through_its_creation_handle_which_shares_nothing() {
    // Several hash buffers, read by position from the asynchronous handle.
    let content: Vec<u8> = (0..300 * 1024).map(|index| (index % 251) as u8).collect();
    let (_root, destination, output) = copied(&content, false);
    assert_eq!(output.content, hash_of(&content));
    assert_eq!(fs::read(&destination).unwrap_err().raw_os_error(), Some(32));
    drop(output);
    assert_eq!(fs::read(&destination).unwrap(), content);
}

#[test]
fn an_empty_copy_is_verified_through_its_creation_handle() {
    let (_root, destination, output) = copied(b"", false);
    assert_eq!(output.content, hash_of(b""));
    drop(output);
    assert_eq!(fs::read(&destination).unwrap(), b"");
}

#[test]
fn a_shared_output_lets_readers_in_and_reads_in_order() {
    let (_root, destination, mut output) = copied(b"compressed later", true);
    assert_eq!(fs::read(&destination).unwrap(), b"compressed later");
    // As compression takes it, from its start.
    output.file.rewind().unwrap();
    let mut content = Vec::new();
    output.file.read_to_end(&mut content).unwrap();
    assert_eq!(content, b"compressed later");
}

#[test]
fn a_large_copy_is_verified_while_the_native_copy_finishes() {
    // Past the early hash threshold, with a partial last block.
    let content: Vec<u8> = (0..(9 << 20) + 4321)
        .map(|index| (index % 251) as u8)
        .collect();
    let (_root, destination, output) = copied(&content, false);
    assert_eq!(output.content, hash_of(&content));
    drop(output);
    assert_eq!(fs::read(&destination).unwrap(), content);
}

#[test]
fn a_large_copy_with_an_alternate_stream_and_readonly_is_verified() {
    // CopyFileEx copies the stream and applies readonly after the main stream.
    let content: Vec<u8> = (0..(9 << 20) + 17)
        .map(|index| (index % 241) as u8)
        .collect();
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::write(&source, &content).unwrap();
    fs::write(
        root.path().join("source:Zone.Identifier"),
        b"[ZoneTransfer]\r\nZoneId=3\r\n",
    )
    .unwrap();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_234_567_890);
    let dated = fs::File::options().write(true).open(&source).unwrap();
    dated.set_modified(old).unwrap();
    drop(dated);
    let mut permissions = fs::metadata(&source).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&source, permissions.clone()).unwrap();
    let parents = super::super::path_parents::HeldParents::new(&destination).unwrap();
    let output = copy_with_parents_observed(
        &source,
        &destination,
        false,
        None,
        None,
        parents,
        &mut |_| Ok(()),
        None,
        false,
        Compare::Copy,
    )
    .unwrap();
    assert_eq!(output.content, hash_of(&content));
    drop(output);
    assert_eq!(fs::read(&destination).unwrap(), content);
    assert_eq!(
        fs::read(root.path().join("destination:Zone.Identifier")).unwrap(),
        b"[ZoneTransfer]\r\nZoneId=3\r\n"
    );
    let written = fs::metadata(&destination).unwrap();
    assert!(written.permissions().readonly());
    // The stream, written after the content, leaves the date.
    assert_eq!(written.modified().unwrap(), old);
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&source, permissions.clone()).unwrap();
    fs::set_permissions(&destination, permissions).unwrap();
}

#[test]
fn a_copy_cancelled_after_its_early_verification_started_is_removed() {
    let content: Vec<u8> = (0..(9 << 20) + 3)
        .map(|index| (index % 239) as u8)
        .collect();
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::write(&source, &content).unwrap();
    // A second stream keeps CopyFileEx calling back after the main stream is written.
    fs::write(root.path().join("source:extra"), b"second stream").unwrap();
    let parents = super::super::path_parents::HeldParents::new(&destination).unwrap();
    let mut whole = 0;
    let error = copy_with_parents_observed(
        &source,
        &destination,
        false,
        None,
        None,
        parents,
        &mut |bytes| {
            if bytes == content.len() as u64 {
                whole += 1;
                if whole == 2 {
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
            Ok(())
        },
        None,
        false,
        Compare::Copy,
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!destination.exists());
}

#[test]
fn a_copy_flushed_by_windows_is_verified_as_it_is_written() {
    // Past the windowed flush threshold, its last window partial.
    let content: Vec<u8> = (0..(70 << 20) + 999)
        .map(|index| (index % 233) as u8)
        .collect();
    let (_root, destination, output) = copied(&content, false);
    assert_eq!(output.content, hash_of(&content));
    drop(output);
    assert_eq!(fs::read(&destination).unwrap(), content);
}
