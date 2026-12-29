use super::*;
use crate::utils::archive_links::settle;

fn listed(archive: &Path, path: &str, member: Option<ArchiveMember>) -> FileEntry {
    FileEntry {
        path: archive.join(path).to_string_lossy().into_owned(),
        size: if member.is_some() { 0 } else { 7 },
        archive_member: member.map(Box::new),
        ..FileEntry::default()
    }
}

fn symbolic(target: &str) -> Option<ArchiveMember> {
    Some(ArchiveMember::SymbolicLink(Some(target.into())))
}

#[test]
fn links_keep_their_kind_and_target_through_an_index_and_a_folder() {
    let archive = Path::new("a.tar");
    let mut entries = vec![
        listed(archive, "docs/one", None),
        listed(archive, "docs/deep/link", symbolic("../one")),
        listed(archive, "latest", symbolic("docs")),
        listed(archive, "gone", symbolic("/etc/passwd")),
        listed(archive, "unread", Some(ArchiveMember::SymbolicLink(None))),
        listed(
            archive,
            "same",
            Some(ArchiveMember::HardLink("docs/one".into())),
        ),
        listed(
            archive,
            "lost",
            Some(ArchiveMember::HardLink("none".into())),
        ),
        listed(archive, "opaque", Some(ArchiveMember::UnreadableLink)),
        listed(archive, "pipe", Some(ArchiveMember::Special)),
    ];
    settle(archive, &mut entries);
    let shape = |entry: &FileEntry| {
        (
            entry.is_dir,
            entry.is_symlink,
            entry.is_broken_link,
            entry.size,
            entry.archive_member.clone(),
        )
    };
    let states: Vec<_> = entries
        .iter()
        .map(shape)
        .map(|s| (s.0, s.1, s.2, s.3))
        .collect();
    assert_eq!(
        states,
        [
            (false, false, false, 7),
            (false, true, false, 0),
            (true, true, false, 0),
            (false, true, true, 0),
            (false, true, false, 0),
            (false, false, false, 7),
            (false, true, true, 0),
            (false, true, true, 0),
            (false, false, false, 0),
        ]
    );
    let mut reply = Vec::new();
    encode_index(Ok(entries.clone()), archive, &mut reply).unwrap();
    let read = decode_index(&reply, archive, &|| Ok(())).unwrap();
    assert!(read.iter().map(shape).eq(entries.iter().map(shape)));
    for end in 0..reply.len() {
        assert!(decode_index(&reply[..end], archive, &|| Ok(())).is_err());
    }

    let mut reply = Vec::new();
    encode_listed(Ok(entries.clone()), archive, "", &mut reply).unwrap();
    let folder = decode_listed(reply, archive, "").unwrap();
    // The folder, not the link found first inside a folder of its name.
    let docs = folder.entries.iter().find(|e| e.name == "docs").unwrap();
    assert_eq!(shape(docs), (true, false, false, 0, None));
    let latest = folder.entries.iter().find(|e| e.name == "latest").unwrap();
    assert_eq!(latest.archive_member.as_deref(), symbolic("docs").as_ref());
    let deep = directory_entries(archive, "docs", entries.iter().rev()).unwrap();
    let deep = deep.iter().find(|e| e.name == "deep").unwrap();
    assert_eq!(shape(deep), (true, false, false, 0, None));
    assert_eq!(folder.index.unwrap().validate(archive).unwrap().len(), 9);
}

#[test]
fn a_reply_that_lies_about_a_link_is_refused() {
    let archive = Path::new("a.tar");
    let reply = |flags: u8, member: &[u8]| {
        let mut reply = INDEX_MAGIC.to_vec();
        reply.push(0);
        reply.extend(1u32.to_le_bytes());
        reply.extend(1u32.to_le_bytes());
        reply.push(flags);
        reply.extend([0; 16]);
        reply.extend(member);
        reply.push(b'a');
        decode_index(&reply, archive, &|| Ok(()))
    };
    let member = |kind: u8, target: &[u8]| {
        let mut member = vec![kind];
        member.extend((target.len() as u32).to_le_bytes());
        member.extend(target);
        member
    };
    assert!(reply(0, &[]).is_ok());
    assert!(reply(SYMLINK | MEMBER, &member(1, b"x")).is_ok());
    for (flags, member) in [
        // A link nothing explains, a broken one that is no link, an unknown flag.
        (SYMLINK, vec![]),
        (BROKEN | MEMBER, member(3, b"")),
        (64, vec![]),
        (MEMBER, vec![]),
        (MEMBER, member(5, b"")),
        (MEMBER, member(0, b"x")),
        (MEMBER, member(1, b"")),
        (MEMBER, member(2, b"")),
        (MEMBER, member(3, b"x")),
        (MEMBER, member(4, b"x")),
        (MEMBER, member(1, b"a\nb")),
        (MEMBER, member(1, &[0xff])),
        (MEMBER, member(1, &[b'a'; 4097])),
        (MEMBER, vec![1, 255, 255, 255, 255]),
    ] {
        assert!(reply(flags, &member).is_err(), "{flags} {member:?}");
    }
}
