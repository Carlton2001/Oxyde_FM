//! In-memory peer for framed codec and disk fixture tests.
use super::*;
use oxyde_archive_protocol::utils::archive_io_protocol::Wire;
use oxyde_archive_protocol::utils::archive_io_state::ExtractionState;
use std::collections::HashMap;
use std::io::{Cursor, SeekFrom};
use std::sync::{Arc, Mutex};

pub(super) struct Broker {
    worker: Wire,
    parent: Wire,
    pub(super) sources: HashMap<u64, Vec<u8>>,
    pub(super) metadata: Vec<Entry>,
    pub(super) output: Cursor<Vec<u8>>,
    output_limit: u64,
    pub(super) state: Option<ExtractionState>,
    pub(super) extracted: HashMap<u64, Vec<u8>>,
    pub(super) read_bytes: u64,
    pub(super) exchanges: u64,
    pub(super) finished: bool,
}
impl Broker {
    pub(super) fn new() -> Self {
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
pub(super) fn limits(bytes: u64) -> Limits {
    Limits {
        entries: 100,
        bytes,
        depth: 64,
        seconds: 120,
        decoded: bytes,
    }
}
pub(super) fn decoded(
    format: Format,
    bytes: Vec<u8>,
    selected: Option<&str>,
    allowance: u64,
) -> Broker {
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
            repeats: false,
            last_names: false,
            skips: false,
            password: None,
            extras: false,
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

pub(super) fn failing_decode(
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
            repeats: false,
            last_names: false,
            skips: false,
            password: None,
            extras: false,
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
