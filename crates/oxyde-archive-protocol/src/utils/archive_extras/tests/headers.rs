use super::*;

fn header(user: &[u8], names: [&[u8]; 2]) -> [u8; 512] {
    let mut header = [0; 512];
    header[108..108 + user.len()].copy_from_slice(user);
    header[257..262].copy_from_slice(b"ustar");
    for (start, name) in [265, 297].into_iter().zip(names) {
        header[start..start + name.len()].copy_from_slice(name);
    }
    header
}

#[test]
fn what_a_member_is_never_comes_with_what_is_said_of_it() {
    let records: [(&[u8], &[u8]); 8] = [
        (b"path", b"elsewhere"),
        (b"linkpath", b"/etc/passwd"),
        (b"size", b"9"),
        (b"GNU.sparse.name", b"other"),
        (b"mtime", b"1600000000.25"),
        (b"SCHILY.xattr.user.a", b"\xff\0"),
        (b"SCHILY.xattr.user.b", b"two\nlines"),
        (b"\xff", b"unnamed"),
    ];
    let extras = Extras::of_tar(&header(b"0001750", [b"camille", b""]), records);
    let owner = extras.owner.clone().unwrap();
    assert_eq!((owner.user, owner.group), (0o1750, 0));
    assert_eq!((&*owner.user_name, &*owner.group_name), ("camille", ""));
    let keys: Vec<_> = extras.records.iter().map(|it| it.key.as_str()).collect();
    assert_eq!(keys, ["mtime", "SCHILY.xattr.user.a"]);
    extras.validate().unwrap();
    let text = serde_json::to_string(&extras).unwrap();
    assert!(text.contains(r#""value":"ff00""#), "{text}");
    assert_eq!(serde_json::from_str::<Extras>(&text).unwrap(), extras);

    // A worker cannot give back what the parent would not keep.
    for key in ["path", "linkpath", "size", "GNU.sparse.map", "a=b", ""] {
        let mut forged = extras.clone();
        forged.records[0].key = key.into();
        assert!(forged.validate().is_err(), "{key}");
    }
    let mut forged = extras.clone();
    forged.owner.as_mut().unwrap().user_name = "x".repeat(33);
    assert!(forged.validate().is_err());
    forged = extras.clone();
    forged.attributes = Some(0x400);
    assert!(forged.validate().is_err());
    forged = extras;
    forged.records[0].value = vec![b'x'; MAX_RECORDS];
    assert!(forged.validate().is_err());
}

#[test]
fn only_a_parent_that_rebuilds_a_whole_archive_asks_for_them() {
    use crate::utils::archive_io_protocol::{Frame, Limits, Message, Operation};
    let asked = |format, selected: Option<&str>| {
        let operation = Operation::Decode {
            format,
            source_size: 1,
            selected: selected.map(str::to_owned),
            stream_name: None,
            password: None,
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            extras: true,
            limits: Limits {
                entries: 1,
                bytes: 1,
                depth: 1,
                seconds: 1,
                decoded: 1,
            },
        };
        Frame::new(Message::Start { operation }).validate().is_ok()
    };
    for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarGz] {
        assert!(asked(format, None) && !asked(format, Some("a")));
    }
    assert!(!asked(Format::Rar, None) && !asked(Format::Iso, None));
    for (bytes, accepted) in [
        (MAX_ARCHIVE_COMMENT, true),
        (MAX_ARCHIVE_COMMENT + 1, false),
    ] {
        let comment = Frame::data(Message::Comment, vec![0; bytes]);
        assert_eq!(comment.validate().is_ok(), accepted);
    }
}

#[test]
fn a_header_that_says_nothing_or_too_much_has_none() {
    let none = Extras::of_tar(&header(b"0000000", [b"", b""]), []);
    assert_eq!(none.told(&mut 100), None);
    // A number of more than 63 bits, and a negative one.
    for user in [&[0x80, 1, 0, 0, 0, 0, 0, 0][..], &[0xff; 8]] {
        let owner = Extras::of_tar(&header(user, [b"a", b""]), []).owner;
        let expected = (user[0] == 0x80).then_some(1 << 48);
        assert_eq!(owner.map(|owner| owner.user), expected);
    }
    let commented = Extras::of_windows(0x8420, 0x20, "comment");
    assert_eq!(commented.attributes, None);
    let mut left = 10;
    assert!(commented.clone().told(&mut left).is_some());
    assert_eq!((left, commented.told(&mut left)), (3, None));
    let large = vec![b'x'; MAX_RECORDS];
    let records: [(&[u8], &[u8]); 1] = [(b"SCHILY.xattr.user.a", &large)];
    let extras = Extras::of_tar(&header(b"0000001", [b"", b""]), records);
    assert!(extras.owner.is_some() && extras.records.is_empty());
}
