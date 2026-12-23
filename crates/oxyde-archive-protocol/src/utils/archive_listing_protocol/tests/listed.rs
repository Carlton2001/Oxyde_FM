use super::*;

const ARCHIVE: &str = "selected.zip";

fn member(relative: &str) -> FileEntry {
    FileEntry {
        path: Path::new(ARCHIVE)
            .join(relative)
            .to_string_lossy()
            .into_owned(),
        size: 12,
        modified: 34,
        ..FileEntry::default()
    }
}

fn reply(entries: Vec<FileEntry>, internal: &str) -> Vec<u8> {
    let mut reply = Vec::new();
    encode_listed(Ok(entries), Path::new(ARCHIVE), internal, &mut reply).unwrap();
    reply
}

fn facts(entries: &[FileEntry]) -> Vec<(String, String, bool, u64, u64)> {
    entries
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                entry.path.clone(),
                entry.is_dir,
                entry.size,
                entry.modified,
            )
        })
        .collect()
}

/// The folder as a listing without index gives it.
fn alone(entries: Vec<FileEntry>, internal: &str) -> Vec<FileEntry> {
    let archive = Path::new(ARCHIVE);
    let mut bytes = Vec::new();
    encode(directory_entries(archive, internal, entries), &mut bytes).unwrap();
    decode(&bytes, archive, internal).unwrap()
}

#[test]
fn a_folder_comes_with_the_index_it_was_taken_from() {
    let archive = Path::new(ARCHIVE);
    let entries = || {
        vec![
            member("docs/a.txt"),
            member("root.txt"),
            member("docs/b/c.txt"),
        ]
    };
    for internal in ["", "docs", "docs/b"] {
        let listed = decode_listed(reply(entries(), internal), archive, internal).unwrap();
        assert_eq!(
            facts(&listed.entries),
            facts(&alone(entries(), internal)),
            "{internal}"
        );
        let index = listed.index.unwrap().validate(archive).unwrap();
        assert_eq!(index.len(), 3);
        // Any other folder comes from this index as its own listing gives it.
        for other in ["", "docs", "docs/b"] {
            assert_eq!(
                facts(&directory_entries(archive, other, &index).unwrap()),
                facts(&alone(entries(), other)),
                "{other}"
            );
        }
    }
}

#[test]
fn an_index_that_cannot_be_sent_leaves_the_folder_alone() {
    let archive = Path::new(ARCHIVE);
    // Few enough for a folder, too many for an index in the parent.
    let entries: Vec<_> = (0..MAX_REPLY / std::mem::size_of::<FileEntry>())
        .map(|index| member(&format!("docs/{index}")))
        .collect();
    let expected = facts(&alone(entries.clone(), ""));
    let bytes = reply(entries, "");
    assert!(bytes.starts_with(MAGIC));
    let listed = decode_listed(bytes, archive, "").unwrap();
    assert_eq!(facts(&listed.entries), expected);
    assert!(listed.index.is_none());
}

/// The worker does not check the names of the index: the folder would wait for it.
#[test]
fn only_the_parent_checks_the_index_beside_a_folder() {
    let archive = Path::new(ARCHIVE);
    let entries = || {
        let mut folder = member("docs");
        folder.is_dir = true;
        let mut hidden = member("docs/école.txt");
        hidden.is_hidden = true;
        vec![folder, hidden, member("docs/b/c.txt")]
    };
    let mut whole = Vec::new();
    encode_index(Ok(entries()), archive, &mut whole).unwrap();
    assert!(reply(entries(), "docs").ends_with(&whole));

    let duplicate = vec![member("a.txt"), member("a.txt")];
    let deep = vec![member(&["d"; 65].join("/")), member("a.txt")];
    for entries in [duplicate, deep] {
        let expected = facts(&alone(entries.clone(), ""));
        let listed = decode_listed(reply(entries, ""), archive, "").unwrap();
        assert_eq!(facts(&listed.entries), expected);
        assert!(listed.index.unwrap().validate(archive).is_none());
    }
}

#[test]
fn a_refused_index_never_costs_the_folder_and_errors_keep_their_type() {
    let archive = Path::new(ARCHIVE);
    let mut bytes = reply(vec![member("a.txt"), member("b.txt")], "");
    *bytes.last_mut().unwrap() = b'/';
    let listed = decode_listed(bytes.clone(), archive, "").unwrap();
    assert_eq!(listed.entries.len(), 2);
    assert!(listed.index.unwrap().validate(archive).is_none());
    // A length outside the reply, then a folder cut short.
    bytes[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_listed(bytes.clone(), archive, "").is_err());
    bytes[8..12].copy_from_slice(&20u32.to_le_bytes());
    assert!(decode_listed(bytes, archive, "").is_err());

    let mut refusal = Vec::new();
    encode_listed(
        Err(ArchivePasswordFailure::Wrong.into()),
        archive,
        "",
        &mut refusal,
    )
    .unwrap();
    let error = decode_listed(refusal, archive, "").err().unwrap();
    assert_eq!(
        ArchivePasswordFailure::from_message(&error.to_string()),
        Some(ArchivePasswordFailure::Wrong)
    );
    let mut missing = Vec::new();
    encode_listed(Ok(vec![member("a.txt")]), archive, "absent", &mut missing).unwrap();
    let error = decode_listed(missing, archive, "absent").err().unwrap();
    assert!(error.to_string().contains(DIRECTORY_NOT_FOUND));
}
