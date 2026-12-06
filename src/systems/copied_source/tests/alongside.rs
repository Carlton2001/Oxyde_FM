use super::*;
use crate::systems::copy_stages::{CopyStages, Scope};
use std::sync::Arc;

#[test]
fn a_source_read_beside_its_copy_is_not_read_again_before_removal() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source");
    std::fs::write(&path, vec![3u8; 300_000]).unwrap();
    let expected = blake3::hash(&[3u8; 300_000]).to_hex().to_string();
    let stages = Arc::new(CopyStages::default());
    let _scope = Scope::enter(Some(stages.clone()));
    let mut held = CopiedSource::open(&path).unwrap();
    held.hash_alongside(&mut || Ok(()));
    assert_eq!(stages.verified(), 300_000);
    held.verify(&expected, &mut || Ok(())).unwrap();
    assert_eq!(stages.verified(), 300_000);
    held.remove_verified(&mut || Ok(())).unwrap();
    assert!(!path.exists());
}

#[test]
fn a_source_written_after_its_read_beside_the_copy_is_read_again() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source");
    std::fs::write(&path, b"original").unwrap();
    let expected = blake3::hash(b"original").to_hex().to_string();
    let mut held = CopiedSource::open(&path).unwrap();
    held.hash_alongside(&mut || Ok(()));
    // Same length and content size: only the change time tells the write apart.
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .write_all_at(b"changed!", 0)
        .unwrap();
    assert!(held.verify(&expected, &mut || Ok(())).is_err());
    assert!(path.exists());
}

use std::os::unix::fs::FileExt;
