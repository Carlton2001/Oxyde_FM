use super::*;
use oxyde_core::utils::archive_codec::Codec;

fn start(format: Format, stream_name: Option<&str>) -> io::Result<()> {
    Frame::new(Message::Start {
        operation: Operation::Decode {
            format,
            source_size: 1,
            selected: None,
            stream_name: stream_name.map(str::to_owned),
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            password: None,
            extras: false,
            limits: Limits {
                entries: 1,
                bytes: 1,
                depth: 1,
                seconds: 1,
                decoded: 1,
            },
        },
    })
    .validate()
}

#[test]
fn only_a_single_compressed_file_carries_one_safe_member_name() {
    assert!(start(Format::Stream(Codec::Gzip), Some("notes.txt")).is_ok());
    for name in [
        None,
        Some(""),
        Some("../notes"),
        Some("dir/notes"),
        Some("dir\\notes"),
    ] {
        assert!(
            start(Format::Stream(Codec::Gzip), name).is_err(),
            "{name:?}"
        );
    }
    assert!(start(Format::TarGz, Some("notes.txt")).is_err());
    assert!(start(Format::TarGz, None).is_ok());
}

#[test]
fn encoders_exist_for_writable_tar_codecs_only() {
    let encode_within = |format, memory| {
        Frame::new(Message::Start {
            operation: Operation::Encode {
                format,
                quality: Quality::Fast,
                entries: 1,
                output_limit: 1,
                memory,
                password: None,
                comment: Vec::new(),
                limits: Limits {
                    entries: 1,
                    bytes: 1,
                    depth: 1,
                    seconds: 1,
                    decoded: 1,
                },
            },
        })
        .validate()
    };
    let encode = |format| encode_within(format, encode_memory(format));
    for format in [
        Format::Zip,
        Format::SevenZip,
        Format::Tar,
        Format::TarZst,
        Format::TarGz,
        Format::TarXz,
        Format::TarBz2,
        Format::TarLz4,
    ] {
        assert!(encode(format).is_ok(), "{format:?}");
    }
    for format in [Format::TarLzma, Format::Stream(Codec::Gzip), Format::Iso] {
        assert!(encode(format).is_err(), "{format:?}");
    }
    assert!(encode_within(Format::SevenZip, MAX_ENCODE_MEMORY).is_ok());
    for memory in [0, MIN_ENCODE_MEMORY - 1, MAX_ENCODE_MEMORY + 1, u64::MAX] {
        assert!(encode_within(Format::SevenZip, memory).is_err(), "{memory}");
    }
}

#[test]
fn only_a_whole_zip_or_7z_tells_the_names_it_repeats() {
    let start = |field, format, selected: Option<&str>| {
        let json = format!(
            r#"{{"kind":"Start","operation":{{"mode":"Decode","format":"{format}","source_size":1,"selected":{},"{field}":true,"limits":{{"entries":1,"bytes":1,"depth":1,"seconds":1,"decoded":1}}}}}}"#,
            selected.map_or("null".into(), |name| format!("{name:?}")),
        );
        Frame::new(serde_json::from_str(&json).unwrap()).validate()
    };
    for format in ["Zip", "SevenZip"] {
        assert!(start("repeats", format, None).is_ok());
        assert!(start("repeats", format, Some("a.txt")).is_err());
        assert!(start("last_names", format, None).is_err());
    }
    assert!(start("repeats", "Tar", None).is_err());
    for selected in [None, Some("a.txt")] {
        assert!(start("last_names", "TarGz", selected).is_ok());
    }
}

#[test]
fn only_a_rar_carries_volumes_or_asks_for_its_manifest_alone() {
    let start = |format, volumes: Vec<u64>, manifest_only, selected: Option<&str>| {
        Frame::new(Message::Start {
            operation: Operation::Decode {
                format,
                source_size: 1,
                selected: selected.map(str::to_owned),
                stream_name: None,
                password: None,
                volumes,
                manifest_only,
                repeats: false,
                last_names: false,
                skips: false,
                extras: false,
                limits: Limits {
                    entries: 1,
                    bytes: 1,
                    depth: 1,
                    seconds: 1,
                    decoded: 1,
                },
            },
        })
        .validate()
    };
    assert!(start(Format::Rar, vec![5, 3], false, Some("a.txt")).is_ok());
    assert!(start(Format::Rar, vec![5], true, None).is_ok());
    assert!(start(Format::Zip, vec![5], false, None).is_err());
    assert!(start(Format::Zip, Vec::new(), true, None).is_err());
    assert!(start(Format::Rar, vec![0], false, None).is_err());
    assert!(start(Format::Rar, Vec::new(), true, Some("a.txt")).is_err());
    assert!(start(Format::Rar, vec![1; MAX_VOLUMES], false, None).is_err());
}
