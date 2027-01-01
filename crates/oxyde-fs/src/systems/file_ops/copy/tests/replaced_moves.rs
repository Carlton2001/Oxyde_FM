use super::*;
use std::fs;

/// The source of a move only goes once the device has the new name of its copy.
#[test]
fn a_moved_replacement_waits_for_the_flush_of_its_batch() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::write(&source, b"moved").unwrap();
    fs::write(&destination, b"replaced").unwrap();
    let output =
        crate::systems::file_copy::copy_with_source(&source, &destination, true, None, &mut |_| {
            Ok(())
        })
        .unwrap();
    let batch = MoveBatch::new(Pending::default());
    assert!(!batch.owe_name(&output).unwrap());
    drop(output);
    // Its creation handle, which shares nothing, is kept: Windows flushes through no reader.
    assert!(fs::read(&destination).is_err());
    batch.volumes.flush().unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"moved");
}

#[test]
fn a_replacement_held_by_a_reader_owes_a_flush_of_its_own() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::write(&source, b"moved").unwrap();
    fs::write(&destination, b"replaced").unwrap();
    let mut output =
        crate::systems::file_copy::copy_with_source(&source, &destination, true, None, &mut |_| {
            Ok(())
        })
        .unwrap();
    output.file = fs::File::open(&source).unwrap();
    let batch = MoveBatch::new(Pending::default());
    assert!(batch.owe_name(&output).unwrap());
    output.sync_name().unwrap();
}
