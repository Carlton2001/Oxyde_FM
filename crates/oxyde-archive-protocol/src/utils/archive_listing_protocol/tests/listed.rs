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
    let entries: Vec<_> = (0..MAX_MEMORY / std::mem::size_of::<FileEntry>())
        .map(|index| member(&format!("docs/{index}")))
        .collect();
    let expected = facts(&alone(entries.clone(), ""));
    let bytes = reply(entries, "");
    assert!(bytes.starts_with(MAGIC));
    let listed = decode_listed(bytes, archive, "").unwrap();
    assert_eq!(facts(&listed.entries), expected);
    assert!(listed.index.is_none());
}

/// As an extraction gives them: the last member of each name.
#[test]
fn a_repeated_name_is_listed_as_its_last_member() {
    let archive = Path::new(ARCHIVE);
    let sized = |relative: &str, size| FileEntry {
        size,
        ..member(relative)
    };
    let folder = |modified| FileEntry {
        is_dir: true,
        modified,
        ..member("docs/deep")
    };
    let linked = |relative: &str, target: &str| FileEntry {
        archive_member: Some(Box::new(ArchiveMember::HardLink(target.into()))),
        ..sized(relative, 0)
    };
    let listed = |entries: &[FileEntry]| -> Vec<(String, bool, u64, u64)> {
        let listed = directory_entries(archive, "docs", entries).unwrap();
        let shape = |it: &FileEntry| (it.name.clone(), it.is_dir, it.size, it.modified);
        listed.iter().map(shape).collect()
    };
    let file = |name: &str, size| (name.to_owned(), false, size, 34);
    let twice = [sized("docs/a", 1), sized("docs/b", 2), sized("docs/a", 3)];
    assert_eq!(listed(&twice), [file("a", 3), file("b", 2)]);
    // A file archived twice is a hard link to itself; one to another file is that file.
    let itself = [sized("docs/a", 1), linked("docs/a", "docs/a")];
    assert_eq!(listed(&itself), [file("a", 1)]);
    let other = [sized("docs/a", 1), linked("docs/a", "docs/b")];
    assert_eq!(listed(&other), [file("a", 0)]);
    // A folder keeps what it holds within reach, and takes its last date.
    let deep = |modified| [("deep".to_owned(), true, 0, modified)];
    let inside = sized("docs/deep/a", 5);
    let held = [folder(1), inside.clone(), folder(2)];
    assert_eq!(listed(&held), deep(2));
    assert_eq!(listed(&[folder(1), inside, sized("docs/deep", 6)]), deep(1));
    assert_eq!(listed(&[sized("docs/deep", 6), folder(3)]), deep(3));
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

/// A TAR updated by `tar -r` is searched, and its members have properties, as its folders show.
#[test]
fn an_index_of_repeated_names_gives_the_last_member_of_each() {
    let archive = Path::new(ARCHIVE);
    let sized = |relative: &str, size| FileEntry {
        size,
        ..member(relative)
    };
    let slashed = |path: &str| path.replace('\\', "/");
    let folder = |modified| FileEntry {
        is_dir: true,
        modified,
        size: 0,
        ..member("docs")
    };
    let itself = FileEntry {
        archive_member: Some(Box::new(ArchiveMember::HardLink("docs/b".into()))),
        ..sized("docs/b", 0)
    };
    let entries = vec![
        folder(1),
        sized("docs/a", 1),
        sized("docs/b", 2),
        sized("other/a", 4),
        sized("docs/a", 3),
        itself,
        folder(2),
        sized("docs", 9),
    ];
    let mut reply = Vec::new();
    encode_index(Ok(entries.clone()), archive, &mut reply).unwrap();
    let index = decode_index(&reply, archive, &|| Ok(())).unwrap();
    let shown: Vec<_> = index
        .iter()
        .map(|it| (slashed(&it.path), it.is_dir, it.size, it.modified))
        .collect();
    let at = |relative: &str| slashed(&member(relative).path);
    assert_eq!(
        shown,
        [
            (at("docs"), true, 0, 2),
            (at("docs/a"), false, 3, 34),
            (at("docs/b"), false, 2, 34),
            (at("other/a"), false, 4, 34),
        ]
    );
    for folder in ["", "docs", "other"] {
        assert_eq!(
            facts(&directory_entries(archive, folder, &index).unwrap()),
            facts(&directory_entries(archive, folder, &entries).unwrap()),
        );
    }
}

#[test]
fn the_index_of_a_large_archive_is_kept() {
    let archive = Path::new(ARCHIVE);
    let name = "n".repeat(40);
    let entries: Vec<_> = (0..90_000)
        .map(|index| member(&format!("docs/{name}{index}")))
        .collect();
    let bytes = reply(entries, "");
    let listed = decode_listed(bytes, archive, "").unwrap();
    assert_eq!(
        listed.index.unwrap().validate(archive).unwrap().len(),
        90_000
    );
}
