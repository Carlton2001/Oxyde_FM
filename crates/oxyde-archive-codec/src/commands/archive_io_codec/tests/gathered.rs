use super::*;
use std::io::Cursor;

/// Counts what reaches the output.
#[derive(Default)]
struct Output {
    bytes: Cursor<Vec<u8>>,
    writes: usize,
}
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        // As the connection: a block at most.
        self.bytes.write(&bytes[..bytes.len().min(MAX_BLOCK)])
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Seek for Output {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(to)
    }
}

#[test]
fn any_sequence_gives_what_a_cursor_gives() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for _ in 0..200 {
        let mut expected = Cursor::new(Vec::new());
        let mut gathered = Gathered::new(Output::default());
        for _ in 0..random(60) + 1 {
            let length = expected.get_ref().len();
            let to = match random(12) {
                0..=6 => {
                    let size = match random(4) {
                        0 => random(8),
                        1 => random(3000),
                        2 => random(MAX_BLOCK),
                        _ => MAX_BLOCK - 2 + random(MAX_BLOCK),
                    };
                    let byte = random(255) as u8 + 1;
                    // An empty write past the end extends a `Cursor`, and no file.
                    let bytes: Vec<u8> = (0..size.max(1)).map(|i| byte ^ (i / 7) as u8).collect();
                    expected.write_all(&bytes).unwrap();
                    gathered.write_all(&bytes).unwrap();
                    SeekFrom::Current(0)
                }
                7 => SeekFrom::Start(random(length + 1) as u64),
                // A header close behind, and back.
                8 => SeekFrom::Current(-(random(expected.position() as usize % 4000 + 1) as i64)),
                9 => SeekFrom::End(-(random(length + 1) as i64)),
                10 => SeekFrom::End(0),
                _ => {
                    gathered.flush().unwrap();
                    let written = gathered.output.bytes.get_ref();
                    assert!(written == expected.get_ref());
                    // Past the end, as a hole.
                    SeekFrom::End(random(50) as i64)
                }
            };
            assert_eq!(gathered.seek(to).unwrap(), expected.seek(to).unwrap());
            assert_eq!(gathered.stream_position().unwrap(), expected.position());
        }
        gathered.flush().unwrap();
        assert!(gathered.output.bytes.get_ref() == expected.get_ref());
        assert!(gathered.seek(SeekFrom::Current(i64::MIN)).is_err());
    }
}

#[test]
fn small_zip_members_share_their_blocks() {
    let mut writer = zip::ZipWriter::new(Gathered::new(Output::default()));
    let options = zip::write::SimpleFileOptions::default();
    let content = |index: usize| vec![index as u8; 1000 + index];
    for index in 0..500 {
        writer.start_file(format!("f{index}"), options).unwrap();
        writer.write_all(&content(index)).unwrap();
    }
    // One whose header is out of reach once it is written.
    let large: Vec<u8> = (0..3 * MAX_BLOCK as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let stored = options.compression_method(zip::CompressionMethod::Stored);
    writer.start_file("large", stored).unwrap();
    writer.write_all(&large).unwrap();
    let mut output = writer.finish().unwrap();
    output.flush().unwrap();
    let writes = output.output.writes;
    assert!(writes < 20, "{writes}");
    let mut archive = zip::ZipArchive::new(output.output.bytes).unwrap();
    assert_eq!(archive.len(), 501);
    for index in 0..501 {
        let mut member = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        io::Read::read_to_end(&mut member, &mut bytes).unwrap();
        let expected = if index == 500 {
            large.clone()
        } else {
            content(index)
        };
        assert!(bytes == expected);
    }
}
