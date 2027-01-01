use super::*;

fn sample() -> Vec<u8> {
    (0..300_000u32)
        .map(|value| (value * 7 % 253) as u8)
        .collect()
}

fn decode(codec: Codec, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut output = Vec::new();
    decoder(codec, bytes)?.read_to_end(&mut output)?;
    Ok(output)
}

fn encode(codec: Codec, content: &[u8], level: Level, threads: usize) -> Vec<u8> {
    let mut encoder = encoder(codec, Vec::new(), level, threads).unwrap();
    encoder.write_all(content).unwrap();
    encoder.flush().unwrap();
    encoder.finish().unwrap()
}

const WRITABLE: [Codec; 5] = [
    Codec::Gzip,
    Codec::Xz,
    Codec::Bzip2,
    Codec::Zstd,
    Codec::Lz4,
];

#[test]
fn every_writable_codec_roundtrips_at_every_level_and_thread_count() {
    let content = sample();
    for codec in WRITABLE {
        assert!(codec.writable());
        for level in [Level::Fast, Level::Normal, Level::Best] {
            for threads in [1, 4] {
                let bytes = encode(codec, &content, level, threads);
                assert!(bytes.len() < content.len(), "{codec:?} {level:?}");
                assert_eq!(
                    decode(codec, &bytes).unwrap(),
                    content,
                    "{codec:?} {level:?} {threads}"
                );
            }
        }
    }
    assert!(!Codec::Lzma.writable());
    assert!(encoder(Codec::Lzma, Vec::new(), Level::Fast, 1).is_err());
}

#[test]
fn concatenated_members_decode_as_one_stream() {
    for codec in WRITABLE {
        let mut bytes = encode(codec, b"first ", Level::Fast, 1);
        bytes.extend(encode(codec, b"second", Level::Fast, 1));
        assert_eq!(decode(codec, &bytes).unwrap(), b"first second", "{codec:?}");
    }
}

#[test]
fn legacy_lzma_streams_decode() {
    let mut encoder = lzma_rust2::LzmaWriter::new_use_header(
        Vec::new(),
        &lzma_rust2::LzmaOptions::with_preset(1),
        None,
    )
    .unwrap();
    encoder.write_all(&sample()).unwrap();
    assert_eq!(
        decode(Codec::Lzma, &encoder.finish().unwrap()).unwrap(),
        sample()
    );
}

/// Written by XZ Utils 5.8: a SHA-256 stream, stream padding, then a CRC32 stream
/// with the x86 BCJ filter.
const XZ_UTILS_STREAMS: [u8; 168] = [
    0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00, 0x00, 0x0a, 0xe1, 0xfb, 0x0c, 0xa1, 0x04, 0xc0, 0x0a, 0x06,
    0x21, 0x01, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xed, 0x40, 0x90, 0xab,
    0x01, 0x00, 0x05, 0x66, 0x69, 0x72, 0x73, 0x74, 0x20, 0x00, 0x00, 0x00, 0x1f, 0x9e, 0xe9, 0xef,
    0x8f, 0x51, 0xc4, 0x03, 0xd9, 0x69, 0xee, 0xc3, 0x42, 0xa0, 0x84, 0xbb, 0xbd, 0x12, 0x6d, 0xfe,
    0x69, 0x15, 0xc9, 0x59, 0x4b, 0x83, 0x87, 0x3c, 0xa0, 0xc1, 0x69, 0x9f, 0x00, 0x01, 0x3e, 0x06,
    0x63, 0x0b, 0x20, 0x88, 0x18, 0x9b, 0x4b, 0x9a, 0x01, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x59, 0x5a,
    0x00, 0x00, 0x00, 0x00, 0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00, 0x00, 0x01, 0x69, 0x22, 0xde, 0x36,
    0x04, 0xc1, 0x0a, 0x06, 0x04, 0x00, 0x21, 0x01, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x43, 0x24, 0x86, 0xbf, 0x01, 0x00, 0x05, 0x73, 0x65, 0x63, 0x6f, 0x6e, 0x64, 0x00, 0x00, 0x00,
    0x69, 0x11, 0x1f, 0xb6, 0x00, 0x01, 0x22, 0x06, 0x3e, 0x56, 0x57, 0x6e, 0x90, 0x42, 0x99, 0x0d,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x01, 0x59, 0x5a,
];

/// Written by `xz --format=lzma`: unknown size and an end marker.
const XZ_UTILS_LZMA: [u8; 35] = [
    0x5d, 0x00, 0x00, 0x10, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x36, 0x19,
    0x49, 0x29, 0x7a, 0x9a, 0x86, 0x9d, 0x56, 0xbd, 0xc2, 0x6b, 0xe2, 0x78, 0x26, 0xff, 0xff, 0x8e,
    0xa2, 0x00, 0x00,
];

#[test]
fn files_written_by_xz_utils_decode() {
    assert_eq!(
        decode(Codec::Xz, &XZ_UTILS_STREAMS).unwrap(),
        b"first second"
    );
    assert_eq!(decode(Codec::Lzma, &XZ_UTILS_LZMA).unwrap(), b"legacy lzma");
    let mut corrupted = XZ_UTILS_STREAMS;
    corrupted[37] ^= 1;
    assert!(decode(Codec::Xz, &corrupted).is_err());
}

#[test]
fn multithreaded_xz_cuts_blocks_and_roundtrips() {
    // Past three 1 MiB dictionaries of the fast preset, so several blocks.
    let content: Vec<u8> = (0..8 * 1024 * 1024u32)
        .map(|value| (value / 3 % 251) as u8)
        .collect();
    let bytes = encode(Codec::Xz, &content, Level::Fast, 4);
    assert_eq!(decode(Codec::Xz, &bytes).unwrap(), content);
}

#[test]
fn best_xz_gets_several_threads_only_from_a_larger_memory() {
    let parallel = |memory| {
        matches!(
            encoder_within(memory, Codec::Xz, Vec::new(), Level::Best, 16).unwrap(),
            Encoder::XzMt(_)
        )
    };
    assert!(!parallel(ENCODER_MEMORY));
    assert!(parallel(3 * ENCODER_MEMORY));
}

#[test]
fn oversized_dictionaries_are_refused_before_allocation() {
    // LZMA-alone header: properties, a valid 2 GiB dictionary, unknown size.
    let mut header = vec![0x5d, 0xf0, 0xff, 0xff, 0x7f];
    header.extend([0xff; 8]);
    header.extend([0; 16]);
    let error = decode(Codec::Lzma, &header).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
}

#[test]
fn empty_foreign_and_truncated_inputs_are_refused() {
    let content = sample();
    for codec in WRITABLE {
        assert!(
            decode(codec, b"").is_err(),
            "{codec:?} accepted an empty file"
        );
        assert!(
            decode(codec, b"plain text").is_err(),
            "{codec:?} accepted text"
        );
        let bytes = encode(codec, &content, Level::Fast, 1);
        assert!(
            decode(codec, &bytes[..bytes.len() / 2]).is_err(),
            "{codec:?} accepted a truncation"
        );
    }
    assert!(decode(Codec::Lzma, b"").is_err());
    assert!(decode(Codec::Lzma, &[0xff; 32]).is_err());
}

#[test]
fn single_file_suffixes_name_their_codec() {
    for (extension, codec) in [
        ("gz", Codec::Gzip),
        ("xz", Codec::Xz),
        ("bz2", Codec::Bzip2),
        ("zst", Codec::Zstd),
        ("lz4", Codec::Lz4),
        ("lzma", Codec::Lzma),
    ] {
        assert_eq!(Codec::from_extension(extension), Some(codec));
    }
    assert_eq!(Codec::from_extension("zip"), None);
}

#[test]
fn zstd_archives_carry_the_checksum_of_their_content() {
    for threads in [1, 4] {
        let mut bytes = encode(Codec::Zstd, &sample(), Level::Fast, threads);
        // The descriptor of the frame, after its magic number.
        assert_eq!(bytes[4] & 0b100, 0b100);
        *bytes.last_mut().unwrap() ^= 1;
        assert!(decode(Codec::Zstd, &bytes).is_err());
    }
}
