//! Filesystem-free archive codecs. The broker owns every input and output object.
use crate::models::CommandError;
#[cfg(test)]
use crate::utils::archive_io_protocol::Timestamp;
use crate::utils::archive_io_protocol::{
    invalid, Entry, Format, Frame, Limits, Message, Operation, Quality, MAX_BLOCK,
};
use crate::utils::archive_io_stream::{Connection, Exchange, Reader, Writer};
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use crate::utils::archive_password::ArchiveSecret;
use crate::utils::archive_security::relative_archive_path;
use std::io::{self, Read, Seek, Write};
use std::time::Duration;

mod encode;
use encode::encode;
pub(crate) use oxyde_archive_codec::commands::archive_io_codec::zip_time;

use oxyde_archive_codec::commands::archive_io_codec::{decode, decode_stream, notify, request};

fn archive_limits(limits: Limits) -> io::Result<ArchiveLimits> {
    Ok(ArchiveLimits {
        max_entries: limits.entries.try_into().map_err(|_| invalid())?,
        max_bytes: limits.bytes,
        max_depth: limits.depth.try_into().map_err(|_| invalid())?,
        max_duration: Duration::from_secs(limits.seconds),
        max_decoded: Some(limits.decoded),
    })
}
#[cfg(test)]
fn empty_entry(id: u64, name: String, directory: bool, size: u64) -> Entry {
    Entry {
        id,
        name,
        directory,
        size: if directory { 0 } else { size },
        modified: None,
        created: None,
        accessed: None,
        mode: if directory { 0o755 } else { 0o644 },
    }
}
fn metadata<T: Exchange>(connection: &Connection<T>, id: u64) -> io::Result<Entry> {
    let frame = request(connection, Frame::new(Message::Source { id }))?;
    let Message::Entry { entry } = frame.message else {
        return Err(invalid());
    };
    if entry.id != id || !frame.data.is_empty() {
        return Err(invalid());
    }
    entry.validate()?;
    Ok(entry)
}

pub fn run<T: Exchange + Send + 'static>(
    connection: Connection<T>,
    operation: Operation,
) -> Result<(), CommandError> {
    let limits = match &operation {
        Operation::Decode { limits, .. } | Operation::Encode { limits, .. } => *limits,
    };
    let budget = ArchiveBudget::new(archive_limits(limits)?);
    let checkpoint = || notify(&connection, Frame::new(Message::Checkpoint));
    match operation {
        Operation::Encode {
            format,
            quality,
            entries,
            output_limit,
            password,
            ..
        } => {
            // Codec finish/MT backpressure can spend seconds computing without an
            // I/O request. Keep the control conversation alive during that work.
            std::thread::scope(|scope| -> Result<(), CommandError> {
                let encoder_connection = connection.clone();
                let handle = scope.spawn(move || {
                    let budget = ArchiveBudget::new(archive_limits(limits)?);
                    let checkpoint =
                        || notify(&encoder_connection, Frame::new(Message::Checkpoint));
                    encode(
                        &encoder_connection,
                        format,
                        quality,
                        entries,
                        output_limit,
                        password.as_ref(),
                        &budget,
                        &checkpoint,
                    )
                });
                while !handle.is_finished() {
                    checkpoint()?;
                    std::thread::sleep(Duration::from_millis(20));
                }
                handle
                    .join()
                    .map_err(|_| io::Error::other("Archive encoder panicked"))?
            })?;
        }
        Operation::Decode {
            format: Format::Stream(codec),
            source_size,
            selected,
            stream_name,
            ..
        } => {
            decode_stream(
                &connection,
                codec,
                source_size,
                stream_name.as_deref().ok_or_else(invalid)?,
                selected.as_deref(),
                &budget,
                &checkpoint,
            )?;
        }
        Operation::Decode {
            format: Format::Rar,
            source_size,
            selected,
            password,
            volumes,
            manifest_only,
            ..
        } => {
            super::archive_rar::decode(
                &connection,
                &super::archive_rar::Sources {
                    first: source_size,
                    later: &volumes,
                    manifest_only,
                },
                selected
                    .as_deref()
                    .map(relative_archive_path)
                    .transpose()?
                    .as_deref(),
                password.as_ref(),
                &budget,
                &checkpoint,
            )?;
        }
        Operation::Decode {
            format,
            source_size,
            selected,
            password,
            ..
        } => {
            decode(
                &connection,
                format,
                source_size,
                selected.as_deref(),
                password.as_ref(),
                &budget,
                &checkpoint,
            )?;
        }
    }
    notify(&connection, Frame::new(Message::Finished))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::archive_io_protocol::Wire;
    use crate::utils::archive_io_state::ExtractionState;
    use std::collections::HashMap;
    use std::io::{Cursor, SeekFrom};
    use std::sync::{Arc, Mutex};

    struct Broker {
        worker: Wire,
        parent: Wire,
        sources: HashMap<u64, Vec<u8>>,
        metadata: Vec<Entry>,
        output: Cursor<Vec<u8>>,
        output_limit: u64,
        state: Option<ExtractionState>,
        extracted: HashMap<u64, Vec<u8>>,
        read_bytes: u64,
        exchanges: u64,
        finished: bool,
    }
    impl Broker {
        fn new() -> Self {
            Self {
                worker: Wire::new([5; 16]),
                parent: Wire::new([5; 16]),
                sources: HashMap::new(),
                metadata: Vec::new(),
                output: Cursor::new(Vec::new()),
                output_limit: 2 * 1024 * 1024,
                state: None,
                extracted: HashMap::new(),
                read_bytes: 0,
                exchanges: 0,
                finished: false,
            }
        }
        fn handle(&mut self, frame: Frame) -> io::Result<Frame> {
            match &frame.message {
                Message::Read {
                    source,
                    offset,
                    length,
                } => {
                    let source_bytes = self.sources.get(source).ok_or_else(invalid)?;
                    let end = offset
                        .checked_add(*length as u64)
                        .filter(|end| *end <= source_bytes.len() as u64)
                        .ok_or_else(invalid)?;
                    self.read_bytes += *length as u64;
                    return Ok(Frame::data(
                        Message::Bytes {
                            source: *source,
                            offset: *offset,
                        },
                        source_bytes[*offset as usize..end as usize].to_vec(),
                    ));
                }
                Message::Write { offset } => {
                    if self.state.is_some()
                        || offset
                            .checked_add(frame.data.len() as u64)
                            .is_none_or(|end| end > self.output_limit)
                    {
                        return Err(invalid());
                    }
                    self.output.seek(SeekFrom::Start(*offset))?;
                    self.output.write_all(&frame.data)?;
                }
                Message::Source { id } => {
                    return Ok(Frame::new(Message::Entry {
                        entry: self.metadata.get(*id as usize).ok_or_else(invalid)?.clone(),
                    }));
                }
                Message::Checkpoint | Message::Flush | Message::Decoded { .. } => {}
                _ => {
                    if let Some(state) = &mut self.state {
                        state.accept(&frame)?;
                        match &frame.message {
                            Message::Begin { id } if !state.entry(*id)?.directory => {
                                self.extracted.insert(*id, Vec::new());
                            }
                            Message::Chunk { id, .. } => {
                                self.extracted
                                    .get_mut(id)
                                    .ok_or_else(invalid)?
                                    .extend_from_slice(&frame.data);
                            }
                            _ => {}
                        }
                    }
                    if frame.message == Message::Finished {
                        self.finished = true;
                    }
                }
            }
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        }
    }
    impl Exchange for Broker {
        fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
            self.exchanges += 1;
            let mut request = Vec::new();
            self.worker.write(&mut request, &frame)?;
            let frame = self.parent.read(&mut request.as_slice())?;
            let reply = self.handle(frame)?;
            let mut bytes = Vec::new();
            self.parent.write(&mut bytes, &reply)?;
            self.worker.read(&mut bytes.as_slice())
        }
    }
    fn limits(bytes: u64) -> Limits {
        Limits {
            entries: 100,
            bytes,
            depth: 64,
            seconds: 120,
            decoded: bytes,
        }
    }
    fn encoded(format: Format, quality: Quality) -> (Vec<u8>, Vec<u8>) {
        let content: Vec<u8> = (0..(MAX_BLOCK + 13))
            .map(|i| ((i * 29 + i / 257) % 256) as u8)
            .collect();
        let mut broker = Broker::new();
        broker.metadata = vec![
            empty_entry(0, "docs".into(), true, 0),
            empty_entry(
                1,
                "docs/école_日本語.txt".into(),
                false,
                content.len() as u64,
            ),
            empty_entry(2, "empty.txt".into(), false, 0),
        ];
        broker.sources.insert(1, content.clone());
        broker.sources.insert(0, Vec::new());
        broker.sources.insert(2, Vec::new());
        let connection = Arc::new(Mutex::new(broker));
        run(
            connection.clone(),
            Operation::Encode {
                format,
                quality,
                entries: 3,
                output_limit: 2 * 1024 * 1024,
                password: None,
                limits: limits(content.len() as u64),
            },
        )
        .unwrap();
        let broker = connection.lock().unwrap();
        assert!(broker.finished);
        (broker.output.get_ref().clone(), content)
    }
    fn decoded(format: Format, bytes: Vec<u8>, selected: Option<&str>, allowance: u64) -> Broker {
        let size = bytes.len() as u64;
        let mut broker = Broker::new();
        broker.sources.insert(0, bytes);
        broker.state = Some(
            ExtractionState::new(
                limits(allowance),
                selected,
                format != Format::Tar
                    && format != Format::TarGz
                    && format != Format::TarXz
                    && format != Format::TarBz2
                    && format != Format::TarZst
                    || selected.is_some(),
            )
            .unwrap(),
        );
        let connection = Arc::new(Mutex::new(broker));
        run(
            connection.clone(),
            Operation::Decode {
                format,
                source_size: size,
                selected: selected.map(str::to_owned),
                stream_name: None,
                volumes: Vec::new(),
                manifest_only: false,
                password: None,
                limits: limits(allowance),
            },
        )
        .unwrap();
        Arc::try_unwrap(connection)
            .ok()
            .unwrap()
            .into_inner()
            .unwrap()
    }

    #[test]
    fn four_encoders_roundtrip_through_framed_streams_at_all_existing_qualities() {
        for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarZst] {
            for quality in [Quality::Fast, Quality::Normal, Quality::Best] {
                let (bytes, content) = encoded(format, quality);
                let result = decoded(format, bytes.clone(), None, content.len() as u64);
                assert!(result.finished);
                assert!(result.state.as_ref().unwrap().finished());
                assert_eq!(result.extracted.len(), 2);
                assert!(result.extracted.values().any(|bytes| *bytes == content));
                assert!(result.extracted.values().any(Vec::is_empty));
                let result = decoded(
                    format,
                    bytes,
                    Some("docs/école_日本語.txt"),
                    content.len() as u64,
                );
                assert_eq!(result.extracted.len(), 1);
                assert_eq!(result.extracted.values().next().unwrap(), &content);
            }
        }
    }

    #[test]
    fn all_tar_compressions_stream_full_and_selected_members() {
        let (tar, content) = encoded(Format::Tar, Quality::Normal);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(&tar).unwrap();
        let mut xz =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        xz.write_all(&tar).unwrap();
        let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
        bz.write_all(&tar).unwrap();
        for (format, bytes) in [
            (Format::TarGz, gzip.finish().unwrap()),
            (Format::TarXz, xz.finish().unwrap()),
            (Format::TarBz2, bz.finish().unwrap()),
        ] {
            let full = decoded(format, bytes.clone(), None, content.len() as u64);
            assert_eq!(full.extracted.len(), 2);
            assert!(full.extracted.values().any(|bytes| *bytes == content));
            let selected = decoded(format, bytes, Some("empty.txt"), content.len() as u64);
            assert_eq!(selected.extracted.len(), 1);
            assert!(selected.extracted.values().all(Vec::is_empty));
        }
    }

    #[test]
    fn iso_uses_the_existing_checked_index_over_a_remote_reader() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("disc.iso");
        super::super::archive::test_iso_image(&path);
        let bytes = std::fs::read(path).unwrap();
        let full = decoded(Format::Iso, bytes.clone(), None, 1024);
        assert!(full.state.as_ref().unwrap().finished());
        assert_eq!(full.extracted.len(), 2);
        let selected = decoded(Format::Iso, bytes, Some("DOCS/README.TXT"), 11);
        assert_eq!(
            selected.extracted.values().collect::<Vec<_>>(),
            vec![&b"ISO content".to_vec()]
        );
    }

    #[test]
    fn plain_tar_selection_skips_neighbor_payloads_on_both_passes() {
        let mut tar = tar::Builder::new(Vec::new());
        for (name, content) in [
            ("large", vec![0; MAX_BLOCK * 2]),
            ("selected", b"safe".to_vec()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, content.as_slice())
                .unwrap();
        }
        let result = decoded(Format::Tar, tar.into_inner().unwrap(), Some("selected"), 4);
        assert!(result.read_bytes < 8 * 1024);
        assert_eq!(result.extracted.values().next().unwrap(), b"safe");
    }

    fn failing_decode(
        format: Format,
        bytes: Vec<u8>,
        selected: Option<&str>,
        allowance: u64,
    ) -> Broker {
        let mut broker = Broker::new();
        let size = bytes.len() as u64;
        broker.sources.insert(0, bytes.clone());
        broker.state = Some(ExtractionState::new(limits(allowance), selected, true).unwrap());
        let connection = Arc::new(Mutex::new(broker));
        assert!(run(
            connection.clone(),
            Operation::Decode {
                format,
                source_size: size,
                selected: selected.map(str::to_owned),
                stream_name: None,
                volumes: Vec::new(),
                manifest_only: false,
                password: None,
                limits: limits(allowance)
            }
        )
        .is_err());
        let broker = Arc::try_unwrap(connection)
            .ok()
            .unwrap()
            .into_inner()
            .unwrap();
        assert!(!broker.finished);
        assert!(!broker.state.as_ref().unwrap().finished());
        assert_eq!(broker.sources[&0], bytes);
        broker
    }

    #[test]
    fn targeted_seven_keeps_block_crc_verification_for_unselected_tail() {
        let folder = tempfile::tempdir().unwrap();
        for corrupt in [false, true] {
            let path = folder.path().join("crc.7z");
            super::super::archive_seven_open::block_crc_fixture_with_method(&path, corrupt, 0);
            let bytes = std::fs::read(path).unwrap();
            if corrupt {
                failing_decode(Format::SevenZip, bytes, Some("selected.txt"), 4);
            } else {
                let result = decoded(Format::SevenZip, bytes, Some("selected.txt"), 4);
                assert_eq!(result.extracted.values().next().unwrap(), b"safe");
                assert_eq!(result.extracted.len(), 1);
            }
        }
    }

    #[test]
    fn unsafe_late_zip_entry_and_truncated_codecs_cannot_finish() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["safe", "../unsafe"] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"safe").unwrap();
        }
        let result = failing_decode(Format::Zip, writer.finish().unwrap().into_inner(), None, 8);
        assert!(result.extracted.is_empty());
        for format in [Format::Zip, Format::SevenZip, Format::Tar, Format::TarZst] {
            let (mut bytes, _) = encoded(format, Quality::Fast);
            bytes.truncate(10);
            failing_decode(format, bytes, None, MAX_BLOCK as u64);
        }
    }

    #[test]
    fn source_budget_is_enforced_before_any_content_and_root_markers_remain_valid() {
        let (bytes, content) = encoded(Format::Zip, Quality::Fast);
        assert!(
            failing_decode(Format::Zip, bytes, None, content.len() as u64 - 1)
                .extracted
                .is_empty()
        );
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Directory);
        header.set_size(0);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, ".", io::empty()).unwrap();
        let result = decoded(Format::Tar, tar.into_inner().unwrap(), None, 0);
        assert!(result.finished);
        assert!(result.extracted.is_empty());
    }

    #[test]
    fn portable_times_roundtrip_on_both_sides_of_unix_epoch() {
        for nanos in [0, 1, 100, 999_999_999] {
            let duration = Duration::new(123, nanos);
            for time in [
                std::time::UNIX_EPOCH + duration,
                std::time::UNIX_EPOCH - duration,
            ] {
                assert_eq!(
                    Timestamp::from_system(time).unwrap().system().unwrap(),
                    time
                );
            }
        }
    }

    mod passwords;
    mod round_trips;
}
#[cfg(test)]
#[path = "archive_io_codec/tests/large_zip.rs"]
mod large_zip_tests;
