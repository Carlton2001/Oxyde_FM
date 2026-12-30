use super::*;
use oxyde_archive_protocol::utils::archive_io_protocol::MAX_ENCODE_MEMORY;

/// A conversation with Turbo on.
struct Turbo(Broker);
impl Exchange for Turbo {
    fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
        self.0.exchange(frame)
    }
    fn turbo(&self) -> bool {
        true
    }
}

/// Two solid blocks: with this memory, four processors compress them side by side.
#[test]
fn solid_blocks_compressed_side_by_side_keep_order_content_and_hidden_names() {
    const SIZE: usize = 70 * 1024 * 1024;
    let mut broker = Broker::new();
    broker.metadata = vec![
        empty_entry(0, "folder".into(), true, 0),
        empty_entry(1, "folder/first.bin".into(), false, SIZE as u64),
        empty_entry(2, "empty.txt".into(), false, 0),
        empty_entry(3, "second.bin".into(), false, SIZE as u64),
    ];
    broker.sources.insert(1, vec![1; SIZE]);
    broker.sources.insert(2, Vec::new());
    broker.sources.insert(3, vec![3; SIZE]);
    let connection = Arc::new(Mutex::new(Turbo(broker)));
    let password = ArchiveSecret::new("correct horse".into());
    run(
        connection.clone(),
        Operation::Encode {
            format: Format::SevenZip,
            quality: Quality::Best,
            entries: 4,
            output_limit: 2 * 1024 * 1024,
            memory: MAX_ENCODE_MEMORY,
            password: password.clone(),
            comment: Vec::new(),
            limits: limits(2 * SIZE as u64),
        },
    )
    .unwrap();
    let broker = &connection.lock().unwrap().0;
    assert!(broker.finished);
    let bytes = broker.output.get_ref().clone();
    // The header holds the names, in UTF-16: a password encrypts it too.
    let name: Vec<u8> = "second".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(!bytes.windows(name.len()).any(|window| window == name));
    assert!(sevenz_rust2::ArchiveReader::new(
        Cursor::new(bytes.clone()),
        sevenz_rust2::Password::empty()
    )
    .is_err());
    let mut archive =
        sevenz_rust2::ArchiveReader::new(Cursor::new(bytes), "correct horse".into()).unwrap();
    assert_eq!(archive.archive().blocks.len(), 2);
    let mut files = Vec::new();
    archive
        .for_each_entries(|entry, reader| {
            let mut content = Vec::new();
            reader.read_to_end(&mut content)?;
            assert!(content.iter().all(|byte| *byte == content[0]));
            files.push((
                entry.name().to_owned(),
                content.len(),
                content.first().copied(),
            ));
            Ok(true)
        })
        .unwrap();
    files.sort();
    assert_eq!(
        files,
        [
            ("empty.txt".to_owned(), 0, None),
            ("folder".to_owned(), 0, None),
            ("folder/first.bin".to_owned(), SIZE, Some(1)),
            ("second.bin".to_owned(), SIZE, Some(3)),
        ]
    );
}
