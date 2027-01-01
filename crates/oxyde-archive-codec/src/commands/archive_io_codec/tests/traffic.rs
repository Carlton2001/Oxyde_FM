//! How many frames a 7z costs: its codecs read and write a few bytes at a time.
use super::*;

/// Counts what the worker asks of its parent.
struct Counted {
    broker: Broker,
    reads: u32,
    writes: u32,
}
impl Exchange for Counted {
    fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
        match frame.message {
            Message::Read { .. } => self.reads += 1,
            Message::Write { .. } => self.writes += 1,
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
    }));
    run(connection.clone(), operation).unwrap();
    let counted = Arc::try_unwrap(connection).ok().unwrap();
    let counted = counted.into_inner().unwrap();
    assert!(counted.broker.finished);
    counted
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
            let mut broker = Broker::new();
            broker.sources.insert(0, bytes.clone());
            let allowance = limits(text.len() as u64);
            broker.state = Some(ExtractionState::new(allowance, selected, true).unwrap());
            let result = counted(
                Operation::Decode {
                    format: Format::SevenZip,
                    source_size: bytes.len() as u64,
                    selected: selected.map(str::to_owned),
                    stream_name: None,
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
            );
            assert!(result.broker.extracted[&0] == text);
            // One for each byte, or each 512 when encrypted, without a window.
            assert!(result.reads < 50, "{}", result.reads);
        }
    }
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
