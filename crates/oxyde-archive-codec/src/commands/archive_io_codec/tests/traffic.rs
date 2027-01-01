//! How many frames an archive costs: codecs read, give and write a few bytes at a time.
use super::*;

/// Counts what the worker asks of its parent.
struct Counted {
    broker: Broker,
    reads: u32,
    writes: u32,
    chunks: Vec<usize>,
}
impl Exchange for Counted {
    fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
        match frame.message {
            Message::Read { .. } => self.reads += 1,
            Message::Write { .. } => self.writes += 1,
            Message::Chunk { .. } => self.chunks.push(frame.data.len()),
            _ => {}
        }
        self.broker.exchange(frame)
    }
}
fn counted(operation: Operation, broker: Broker) -> Counted {
    let connection = Arc::new(Mutex::new(Counted {
        broker,
        reads: 0,
        writes: 0,
        chunks: Vec::new(),
    }));
    run(connection.clone(), operation).unwrap();
    let counted = Arc::try_unwrap(connection).ok().unwrap();
    let counted = counted.into_inner().unwrap();
    assert!(counted.broker.finished);
    counted
}
fn decoded(
    format: Format,
    bytes: Vec<u8>,
    selected: Option<&str>,
    stream_name: Option<&str>,
    password: Option<&str>,
) -> Counted {
    let mut broker = Broker::new();
    let source_size = bytes.len() as u64;
    broker.sources.insert(0, bytes);
    let allowance = limits(1 << 20);
    // A whole TAR is announced as it goes.
    let preflight = selected.is_some() || format.tar_codec().is_none() && format != Format::Tar;
    broker.state = Some(ExtractionState::new(allowance, selected, preflight).unwrap());
    counted(
        Operation::Decode {
            format,
            source_size,
            selected: selected.map(str::to_owned),
            stream_name: stream_name.map(str::to_owned),
            password: password.and_then(|it| ArchiveSecret::new(it.into())),
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            extras: false,
            limits: allowance,
        },
        broker,
    )
}

/// Text that PPMd shortens by about half.
fn words(size: usize) -> Vec<u8> {
    let mut state = 7u32;
    let next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        b"etaoin shrdlu cm"[(state >> 28) as usize]
    };
    std::iter::repeat_with(next).take(size).collect()
}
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

fn seven(methods: Vec<sevenz_rust2::EncoderConfiguration>, content: &[u8]) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    writer.set_content_methods(methods);
    let entry = sevenz_rust2::ArchiveEntry::new_file("text.txt");
    writer.push_archive_entry(entry, Some(content)).unwrap();
    writer.finish().unwrap().into_inner()
}

#[test]
fn a_7z_is_read_by_blocks_whatever_its_method() {
    use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options, PpmdOptions};
    let text = words(1 << 20);
    let password = "correct horse";
    let aes = AesEncoderOptions::new(password.into());
    for (methods, password) in [
        (vec![PpmdOptions::from_level(1).into()], None),
        (vec![Lzma2Options::from_level(1).into()], None),
        (
            vec![aes.into(), Lzma2Options::from_level(1).into()],
            Some(password),
        ),
    ] {
        let bytes = seven(methods, &text);
        for selected in [None, Some("text.txt")] {
            let result = decoded(Format::SevenZip, bytes.clone(), selected, None, password);
            assert!(result.broker.extracted[&0] == text);
            // One for each byte, or each 512 when encrypted, without a window.
            assert!(result.reads < 50, "{}", result.reads);
        }
    }
}

/// The parent does as much for a small block as for a whole one.
#[test]
fn contents_arrive_by_whole_blocks() {
    let text = words(2 * MAX_BLOCK + 1000);
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(text.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "text.txt", &text[..]).unwrap();
    let tar = tar.into_inner().unwrap();
    let gzip = |content: &[u8]| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(content).unwrap();
        encoder.finish().unwrap()
    };
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("text.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&text).unwrap();
    let lzma = sevenz_rust2::encoder_options::Lzma2Options::from_level(1);
    for (format, bytes) in [
        (Format::TarGz, gzip(&tar)),
        (Format::Tar, tar),
        (Format::Zip, zip.finish().unwrap().into_inner()),
        (Format::SevenZip, seven(vec![lzma.into()], &text)),
    ] {
        for selected in [None, Some("text.txt")] {
            let result = decoded(format, bytes.clone(), selected, None, None);
            assert!(result.broker.extracted[&0] == text);
            assert_eq!(result.chunks, [MAX_BLOCK, MAX_BLOCK, 1000], "{format:?}");
        }
    }
    let stream = Format::Stream(oxyde_core::utils::archive_codec::Codec::Gzip);
    let result = decoded(stream, gzip(&text), None, Some("text.txt"), None);
    assert!(result.broker.extracted[&0] == text);
    assert_eq!(result.chunks, [MAX_BLOCK, MAX_BLOCK, 1000]);
}

#[test]
fn an_encrypted_7z_is_written_by_blocks() {
    let content = noise(1 << 20);
    let mut broker = Broker::new();
    broker.metadata = vec![empty_entry(
        0,
        "noise.bin".into(),
        false,
        content.len() as u64,
    )];
    broker.sources.insert(0, content.clone());
    let password = ArchiveSecret::new("correct horse".into());
    let result = counted(
        Operation::Encode {
            format: Format::SevenZip,
            quality: Quality::Fast,
            entries: 1,
            output_limit: 2 * 1024 * 1024,
            memory: oxyde_archive_protocol::utils::archive_io_protocol::encode_memory(
                Format::SevenZip,
            ),
            password,
            comment: Vec::new(),
            limits: limits(content.len() as u64),
        },
        broker,
    );
    // One for each 16 bytes without a buffer.
    assert!(result.writes < 20, "{}", result.writes);
    let bytes = result.broker.output.into_inner();
    let mut archive =
        sevenz_rust2::ArchiveReader::new(Cursor::new(bytes), "correct horse".into()).unwrap();
    assert!(archive.read_file("noise.bin").unwrap() == content);
}
