//! Split RAR archives, listed by the broker's manifest.
use super::native;
use oxyde_archive::commands::archive::{index_archive_for_preview, verify_archive_password};
use oxyde_archive::utils::archive_password::{forget, remember, ArchiveSecret};
use oxyde_core::models::{error::ArchivePasswordFailure, CommandError};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Volumes of a RAR set, written as WinRAR names them.
pub fn rar_set(folder: &Path, password: Option<&str>, headers: bool) -> Vec<PathBuf> {
    let mut builder = rars::Builder::new(rars::ArchiveVersion::Rar50)
        .password(password.map(|value| value.as_bytes().to_vec()))
        .header_encryption(headers)
        .volume_size(Some(64 * 1024));
    let mut state = 0x9E37_79B9u32;
    let noise: Vec<u8> = (0..200_000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect();
    builder.add_directory(b"docs".to_vec(), None, None).unwrap();
    for (name, bytes) in [
        (&b"docs/note.txt"[..], b"secret payload".to_vec()),
        (b"noise.bin", noise),
        (b"last.txt", b"tail".to_vec()),
    ] {
        builder.add_bytes(name.to_vec(), bytes, None, None).unwrap();
    }
    let volumes = builder.build_volumes(None).unwrap();
    assert!(volumes.len() > 2);
    volumes
        .into_iter()
        .enumerate()
        .map(|(index, bytes)| {
            let path = folder.join(format!("set.part{}.rar", index + 1));
            fs::write(&path, bytes).unwrap();
            path
        })
        .collect()
}

fn refusal<T>(result: Result<T, CommandError>) -> Option<ArchivePasswordFailure> {
    result.err().map(|error| {
        ArchivePasswordFailure::from_message(&error.to_string()).expect("a password refusal")
    })
}

/// The viewer indexes a set without checking its password after: both give one answer.
pub fn indexing_a_split_rar_refuses_its_password_as_its_check_does() {
    native(|| {
        for (password, headers) in [(None, false), (Some("right"), false), (Some("right"), true)] {
            let temp = tempfile::tempdir().unwrap();
            let archive = rar_set(temp.path(), password, headers).remove(0);
            for tried in [None, Some("wrong"), Some("right")] {
                match tried {
                    Some(tried) => remember(&archive, ArchiveSecret::new(tried.into()).unwrap()),
                    None => forget(&archive),
                }
                let index = refusal(index_archive_for_preview(&archive, &Default::default()));
                assert_eq!(
                    index,
                    refusal(verify_archive_password(&archive)),
                    "{password:?} {headers} {tried:?}"
                );
                if headers {
                    let expected = match tried {
                        None => Some(ArchivePasswordFailure::Required),
                        Some("wrong") => Some(ArchivePasswordFailure::Wrong),
                        _ => None,
                    };
                    assert_eq!(index, expected);
                }
            }
            forget(&archive);
        }
    });
}
