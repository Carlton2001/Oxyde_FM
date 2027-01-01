//! A damaged compressed TAR is told even when it still decodes, and what follows its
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
        assert!(!connection.1.state.unwrap().unverified(), "{format:?}");
    }
}
/// One member, all of them, and the last of each name.
const SELECTIONS: [(Option<&str>, bool); 3] =
    [(None, false), (Some("noise.bin"), false), (None, true)];
/// Every member was sent, then told unverified.
fn unverified(format: Format, bytes: Vec<u8>, content: Option<&[u8]>) {
    for (selected, last_names) in SELECTIONS {
        let (result, broker) = decoding(format, bytes.clone(), selected, last_names);
        let told = format!("{format:?} {selected:?} {last_names}");
        result.expect(&told);
        let state = broker.state.unwrap();
        assert!(
            broker.finished && state.finished() && state.unverified(),
            "{told}"
        );
        let files = if selected.is_some() { 1 } else { 2 };
        assert_eq!(broker.extracted.len(), files, "{told}");
        if let Some(content) = content {
            assert!(broker.extracted[&0] == content, "{told}");
        }
    }
}
fn refused(format: Format, bytes: Vec<u8>) {
    for (selected, last_names) in SELECTIONS {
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
fn a_changed_byte_that_still_decodes_is_told_once_everything_is_sent() {
    let content = noise(200_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let mut bytes = compressed(format, &tar);
        extracted(format, bytes.clone(), &content);
        if format == Format::TarBz2 {
            // The checksum of the first block: noise does not decode once changed.
            bytes[10] ^= 0x10;
            refused(format, bytes);
            continue;
        }
        let place = bytes.len() / 2;
        bytes[place] ^= 0x10;
        // It does decode: only the checksum tells.
        let codec = format.tar_codec().unwrap();
        let decoder = crate::utils::archive_codec::decoder(codec, &bytes[..]);
        let mut decoded = vec![0; tar.len() - 512];
        decoder.unwrap().read_exact(&mut decoded).unwrap();
        assert!(decoded != tar[..decoded.len()], "{format:?}");
        unverified(format, bytes, None);
    }
}

#[test]
fn a_stream_cut_or_changed_at_its_very_end_still_gives_its_members() {
    let content = noise(200_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let bytes = compressed(format, &tar);
        // The marks and checksums that end each format, in whole or in part.
        for cut in 1..=4 {
            let cut = bytes[..bytes.len() - cut].to_vec();
            unverified(format, cut, Some(&content));
        }
        let mut changed = bytes;
        // The last byte of a bzip2 stream may hold bits that mean nothing.
        let place = changed.len() - 2;
        changed[place] ^= 0x10;
        unverified(format, changed, Some(&content));
    }
    // An LZ4 frame without its checksum and its end mark, between two blocks.
    let bytes = compressed(Format::TarLz4, &tar);
    for cut in 5..=8 {
        let cut = bytes[..bytes.len() - cut].to_vec();
        unverified(Format::TarLz4, cut, Some(&content));
    }
}

/// What the damage hides must be told from what ends a TAR.
#[test]
fn a_stream_cut_before_its_last_member_or_past_other_data_is_refused() {
    let content = noise(200_000);
    let tar = tar_of(&content);
    for format in FORMATS {
        let bytes = compressed(format, &tar);
        refused(format, bytes[..bytes.len() / 2].to_vec());
        // Another TAR after the end of the first, which no reader shows.
        let mut bytes = compressed(format, &[&tar[..], &tar].concat());
        bytes.truncate(bytes.len() - 2);
        refused(format, bytes);
    }
}

/// The decoder takes an LZ4 frame cut between two blocks for a whole one. Where a member ends
/// with a block, what is left has the look of a whole TAR without the zeros that end it.
#[test]
fn a_frame_cut_where_a_block_and_a_member_end_together_is_refused() {
    const BLOCK: usize = 64 * 1024;
    let content = noise(BLOCK - 512);
    let tar = tar_of(&content);
    let info = lz4_flex::frame::FrameInfo::new().block_size(lz4_flex::frame::BlockSize::Max64KB);
    let mut encoder = lz4_flex::frame::FrameEncoder::with_frame_info(info, Vec::new());
    encoder.write_all(&tar).unwrap();
    let bytes = encoder.finish().unwrap();
    extracted(Format::TarLz4, bytes.clone(), &content);
    // Its header, then the length of the first block, whose high bit tells how it is stored.
    let length = u32::from_le_bytes(bytes[7..11].try_into().unwrap()) & 0x7fff_ffff;
    let cut = bytes[..7 + 4 + length as usize].to_vec();
    let decoded = {
        let mut decoded = Vec::new();
        let mut decoder = lz4_flex::frame::FrameDecoder::new(&cut[..]);
        decoder.read_to_end(&mut decoded).unwrap();
        decoded
    };
    assert!(decoded == tar[..BLOCK]);
    let (result, broker) = decoding(Format::TarLz4, cut, None, false);
    assert!(result.is_err() && !broker.finished);
}

/// One that gives all of its members without the zeros that end a TAR is whole.
#[test]
fn a_tar_without_its_end_is_still_given() {
    let content = noise(100_000);
    let tar = tar_of(&content);
    let endless = &tar[..tar.len() - 1024];
    for format in FORMATS {
        extracted(format, compressed(format, endless), &content);
    }
}

/// A stream that never ends stops at the limits, and is no damaged end.
#[test]
fn a_stream_past_the_limits_after_its_members_is_refused() {
    let tar = tar_of(&noise(1000));
    let swollen = [&tar[..], &vec![0; 8 << 20]].concat();
    for format in FORMATS {
        let mut bytes = compressed(format, &swollen);
        refused(format, bytes.clone());
        bytes.truncate(bytes.len() - 2);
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
            // The checksums of the last one come after the last member.
            let last = damaged == 2;
            let place = match format {
                _ if last => part.len() - 2,
                Format::TarBz2 => 10,
                _ => part.len() / 2,
            };
            part[place] ^= 0x10;
            if last {
                unverified(format, parts.concat(), Some(&content));
            } else {
                refused(format, parts.concat());
            }
        }
    }
}
