use super::*;
use crate::models::error::ArchivePasswordFailure;
use crate::utils::archive_io_failure::error_frame;
use crate::utils::{archive_listing_protocol as listing, archive_password::ArchiveSecret};
use std::path::Path;
use zeroize::Zeroizing;

// Independent version-two bytes. Never print either buffer, even on failure.
fn check(frame: Frame, json: &str, data: &[u8]) {
    let mut reference = Zeroizing::new(b"OXAI\x02\x00\x00\x00".to_vec());
    reference.extend([7; 16]);
    reference.extend([0; 8]);
    reference.extend((json.len() as u32).to_le_bytes());
    reference.extend((data.len() as u32).to_le_bytes());
    reference.extend(json.as_bytes());
    reference.extend(data);
    let mut bytes = Zeroizing::new(Vec::new());
    Wire::new([7; 16]).write(&mut *bytes, &frame).unwrap();
    assert!(bytes == reference);
    let mut reader = Wire::new([7; 16]);
    for end in 0..reference.len() {
        assert_eq!(
            reader.read(&mut &reference[..end]).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
    assert!(reader.read(&mut reference.as_slice()).unwrap() == frame);
}

#[test]
fn broker_v2_preserves_binary_data_and_optional_passwords() {
    check(
        Frame::data(Message::Chunk { id: 2, offset: 3 }, vec![0, 255]),
        r#"{"kind":"Chunk","id":2,"offset":3}"#,
        &[0, 255],
    );
    let limits = Limits {
        entries: 2,
        bytes: 3,
        depth: 4,
        seconds: 5,
        decoded: 6,
    };
    for (password, field) in [
        (None, ""),
        (ArchiveSecret::new("é".into()), r#","password":"é""#),
    ] {
        let decode = Operation::Decode {
            format: Format::Zip,
            source_size: 1,
            selected: None,
            stream_name: None,
            password: password.clone(),
            volumes: vec![],
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            extras: false,
            limits,
        };
        let encode = Operation::Encode {
            format: Format::SevenZip,
            quality: Quality::Fast,
            entries: 1,
            output_limit: 2,
            memory: MAX_ENCODE_MEMORY,
            password,
            comment: Vec::new(),
            limits,
        };
        for (operation, prefix) in [
            (
                decode,
                r#"{"mode":"Decode","format":"Zip","source_size":1,"selected":null,"stream_name":null"#,
            ),
            (
                encode,
                r#"{"mode":"Encode","format":"SevenZip","quality":"Fast","entries":1,"output_limit":2,"memory":6442450944"#,
            ),
        ] {
            let json = Zeroizing::new(
                [
                    r#"{"kind":"Start","operation":"#,
                    prefix,
                    field,
                    r#","limits":{"entries":2,"bytes":3,"depth":4,"seconds":5,"decoded":6}}}"#,
                ]
                .concat(),
            );
            check(Frame::new(Message::Start { operation }), &json, &[]);
        }
    }
}

#[test]
fn password_refusals_keep_their_distinct_broker_directory_and_index_codes() {
    let archive = Path::new("a.zip");
    for (failure, code, json) in [
        (
            ArchivePasswordFailure::Required,
            2,
            r#"{"kind":"Failure","cause":"PasswordRequired","limit":0,"detail":"Archive Error: Archive password required [archive-password-required]"}"#,
        ),
        (
            ArchivePasswordFailure::Wrong,
            3,
            r#"{"kind":"Failure","cause":"PasswordWrong","limit":0,"detail":"Archive Error: Archive password rejected [archive-password-wrong]"}"#,
        ),
    ] {
        check(error_frame(&failure.into()), json, &[]);
        for index in [false, true] {
            let mut bytes = Vec::new();
            if index {
                listing::encode_index(Err(failure.into()), archive, &mut bytes).unwrap();
            } else {
                listing::encode(Err(failure.into()), &mut bytes).unwrap();
            }
            let mut reference = if index { b"OXYARIX2" } else { b"OXYARCH2" }.to_vec();
            reference.extend([code, 0, 0, 0, 0]);
            assert_eq!(bytes, reference);
            let decode = |input: &[u8]| {
                if index {
                    listing::decode_index(input, archive, &|| Ok(()))
                } else {
                    listing::decode(input, archive, "")
                }
            };
            for end in 0..bytes.len() {
                assert!(matches!(
                    decode(&bytes[..end]),
                    Err(crate::models::CommandError::ArchiveError(_))
                ));
            }
            assert!(
                matches!(decode(&bytes), Err(crate::models::CommandError::ArchivePassword(value)) if value == failure)
            );
        }
    }
}

/// After an update, a worker or a parent left from the version before is refused at its first
/// bytes: neither ever reads a link as the file it was refused to be.
#[test]
fn the_version_before_is_refused_in_both_directions() {
    let frame = Frame::new(Message::Checkpoint);
    let mut bytes = Vec::new();
    Wire::new([7; 16]).write(&mut bytes, &frame).unwrap();
    bytes[4] = 1;
    let refused = Wire::new([7; 16]).read(&mut bytes.as_slice()).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
    assert_eq!(FLAG, "--oxyde-archive-io-worker-v2");
    let archive = Path::new("a.zip");
    for (magic, index) in [
        (b"OXYARCH1", false),
        (b"OXYARIX1", true),
        (b"OXYARLI1", false),
    ] {
        let mut reply = magic.to_vec();
        reply.extend([0; 5]);
        let decoded = if index {
            listing::decode_index(&reply, archive, &|| Ok(()))
        } else {
            listing::decode(&reply, archive, "")
        };
        assert!(decoded.is_err());
        assert!(listing::decode_listed(reply, archive, "").is_err());
    }
    for flag in [
        listing::HANDLE_FLAG,
        listing::LIST_FLAG,
        listing::INDEX_FLAG,
        listing::VERIFY_FLAG,
        listing::LISTED_FLAG,
    ] {
        assert!(flag.ends_with("-v2"), "{flag}");
    }
}

#[test]
fn links_travel_with_their_kind_and_a_bounded_target() {
    let entry = |special, size, directory| Entry {
        id: 0,
        name: "l".into(),
        directory,
        size,
        mode: 0o777,
        modified: None,
        created: None,
        accessed: None,
        special,
        extras: None,
    };
    check(
        Frame::new(Message::Entry {
            entry: entry(Some(Special::SymbolicLink), 3, false),
        }),
        r#"{"kind":"Entry","entry":{"id":0,"name":"l","directory":false,"size":3,"mode":511,"modified":null,"created":null,"accessed":null,"special":"SymbolicLink"}}"#,
        &[],
    );
    for (special, largest) in [
        (Special::SymbolicLink, 4096),
        (Special::HardLink, 4096),
        (Special::Copy, 4096),
        (Special::WindowsLink, 16384),
        (Special::UnreadableLink, 0),
        (Special::Device, 0),
    ] {
        entry(Some(special), largest, false).validate().unwrap();
        assert!(entry(Some(special), largest + 1, false).validate().is_err());
        assert!(entry(Some(special), 0, true).validate().is_err());
    }
}
