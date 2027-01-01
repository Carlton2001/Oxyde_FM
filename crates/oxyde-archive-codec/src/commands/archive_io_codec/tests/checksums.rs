//! A damaged compressed TAR is refused even when it still decodes, and what follows its
//! compressed stream does not matter.
use super::*;

fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x1234_5678u32;
    let next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    };
    std::iter::repeat_with(next).take(size).collect()
}
fn tar_of(content: &[u8]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, content) in [("noise.bin", content), ("last.txt", b"last")] {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, content).unwrap();
    }
    tar.into_inner().unwrap()
}
/// Noise is stored as it is by every codec but bzip2: a byte changed in it still decodes.
fn compressed(format: Format, content: &[u8]) -> Vec<u8> {
    let codec = format.tar_codec().unwrap();
    let level = crate::utils::archive_codec::Level::Fast;
    let mut encoder = crate::utils::archive_codec::encoder(codec, Vec::new(), level, 1).unwrap();
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}
const FORMATS: [Format; 5] = [
    Format::TarGz,
    Format::TarXz,
    Format::TarBz2,
    Format::TarZst,
    Format::TarLz4,
];

fn extracted(format: Format, bytes: Vec<u8>, content: &[u8]) {
    for (selected, files) in [(None, 2), (Some("noise.bin"), 1)] {
        let connection = decoding(format, bytes.clone(), selected, false);
        connection.0.unwrap();
        assert_eq!(connection.1.extracted.len(), files, "{format:?}");
        assert!(connection.1.extracted[&0] == content, "{format:?}");
    }
}
fn refused(format: Format, bytes: Vec<u8>) {
    // One member, all of them, and the last of each name.
    for (selected, last_names) in [(None, false), (Some("noise.bin"), false), (None, true)] {
        let (result, broker) = decoding(format, bytes.clone(), selected, last_names);
        assert!(result.is_err(), "{format:?} {selected:?} {last_names}");
        assert!(!broker.finished && !broker.state.unwrap().finished());
    }
}
fn decoding(
    format: Format,
    bytes: Vec<u8>,
    selected: Option<&str>,
    last_names: bool,
) -> (Result<(), CommandError>, Broker) {
    let allowance = limits(1 << 20);
    let mut broker = Broker::new();
    let source_size = bytes.len() as u64;
    broker.sources.insert(0, bytes);
    broker.state = Some(ExtractionState::new(allowance, selected, selected.is_some()).unwrap());
    let connection = Arc::new(Mutex::new(broker));
    let result = run(
        connection.clone(),
        Operation::Decode {
            format,
            source_size,
            selected: selected.map(str::to_owned),
            stream_name: None,
            password: None,
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names,
            skips: false,
            extras: false,
            limits: allowance,
        },
    );
    let broker = Arc::try_unwrap(connection).ok().unwrap();
    (result, broker.into_inner().unwrap())
}

#[test]
fn a_changed_byte_that_still_decodes_is_refused() {
    let content = noise(200_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let mut bytes = compressed(format, &tar);
        extracted(format, bytes.clone(), &content);
        let place = match format {
            // The checksum of the block: noise does not decode once changed.
            Format::TarBz2 => 10,
            _ => bytes.len() / 2,
        };
        bytes[place] ^= 0x10;
        if format != Format::TarBz2 {
            // It does decode: only the checksum tells.
            let codec = format.tar_codec().unwrap();
            let mut decoder = crate::utils::archive_codec::decoder(codec, &bytes[..]).unwrap();
            let mut decoded = vec![0; tar.len() - 512];
            decoder.read_exact(&mut decoded).unwrap();
            assert!(decoded != tar[..decoded.len()], "{format:?}");
        }
        refused(format, bytes);
    }
}

#[test]
fn what_follows_the_compressed_stream_is_left_alone() {
    let content = noise(100_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let bytes = compressed(format, &tar);
        let broken = {
            let mut next = compressed(format, &content);
            let middle = next.len() / 2;
            next[middle] ^= 0x10;
            next
        };
        for tail in [
            vec![0; 512],
            vec![0; 3],
            noise(700),
            compressed(format, b"another member"),
            broken,
            bytes[..40].to_vec(),
        ] {
            extracted(format, [&bytes[..], &tail].concat(), &content);
        }
    }
    // Nor after a stream without a checksum, or a TAR on its own.
    let mut writer = lzma_rust2::LzmaWriter::new_use_header(
        Vec::new(),
        &lzma_rust2::LzmaOptions::with_preset(1),
        None,
    )
    .unwrap();
    writer.write_all(&tar).unwrap();
    for (format, bytes) in [
        (Format::TarLzma, writer.finish().unwrap()),
        (Format::Tar, tar),
    ] {
        extracted(format, [bytes, noise(700)].concat(), &content);
    }
}

#[test]
fn a_tar_over_several_members_is_checked_up_to_its_end() {
    let content = noise(150_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let parts: Vec<_> = tar
            .chunks(tar.len() / 3 + 1)
            .map(|part| compressed(format, part))
            .collect();
        extracted(format, parts.concat(), &content);
        extracted(format, [parts.concat(), noise(90)].concat(), &content);
        for damaged in 0..parts.len() {
            let mut parts = parts.clone();
            let part = &mut parts[damaged];
            let place = if format == Format::TarBz2 {
                10
            } else {
                part.len() / 2
            };
            part[place] ^= 0x10;
            refused(format, parts.concat());
        }
    }
}
