//! Members decoded side by side give what one after the other gives: same content, same
//! order, same refusal, for good archives and for hostile ones.
use super::super::broker::*;
use super::*;
use oxyde_archive_protocol::utils::archive_io_state::ExtractionState;
use std::io::Cursor;
use zip::{unstable::write::FileOptionsExt, write::SimpleFileOptions};

type Script = Box<dyn FnMut(u64, &Frame) -> io::Result<()> + Send>;

/// A parent that has Turbo on until the frame `until`, and a script for each frame.
struct Talk {
    broker: Broker,
    until: u64,
    frames: u64,
    script: Script,
    /// The bytes read from the archive.
    read: u64,
    /// Every frame about the content, chunks as their member and length.
    content: Vec<(char, u64, usize)>,
}
impl Exchange for Talk {
    fn exchange(&mut self, frame: Frame) -> io::Result<Frame> {
        self.frames += 1;
        (self.script)(self.frames, &frame)?;
        match frame.message {
            Message::Begin { id } => self.content.push(('b', id, 0)),
            Message::Chunk { id, .. } => match self.content.last_mut() {
                Some(('c', last, length)) if *last == id => *length += frame.data.len(),
                _ => self.content.push(('c', id, frame.data.len())),
            },
            Message::End { id } => self.content.push(('e', id, 0)),
            _ => {}
        }
        let reply = self.broker.exchange(frame)?;
        self.read += reply.data.len() as u64;
        Ok(reply)
    }
    fn turbo(&self) -> bool {
        self.frames < self.until
    }
}

struct Outcome {
    /// The refusal, whole: its text and the kind the interface reads.
    error: Option<String>,
    ended: Vec<(u64, Vec<u8>)>,
    talk: Talk,
}

fn quiet() -> Script {
    Box::new(|_, _| Ok(()))
}
fn decode_until(
    bytes: &[u8],
    until: u64,
    password: Option<&str>,
    limits: Limits,
    script: Script,
) -> Outcome {
    let mut broker = Broker::new();
    broker.sources.insert(0, bytes.to_vec());
    broker.state = Some(ExtractionState::new(limits, None, true).unwrap());
    let connection = Arc::new(Mutex::new(Talk {
        broker,
        until,
        frames: 0,
        script,
        read: 0,
        content: Vec::new(),
    }));
    let result = run(
        connection.clone(),
        Operation::Decode {
            format: Format::Zip,
            source_size: bytes.len() as u64,
            selected: None,
            stream_name: None,
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            password: password.and_then(|password| ArchiveSecret::new(password.into())),
            extras: false,
            limits,
        },
    );
    let talk = Arc::try_unwrap(connection)
        .ok()
        .unwrap()
        .into_inner()
        .unwrap();
    assert_eq!(talk.broker.finished, result.is_ok());
    let ended = talk.content.iter().filter(|(step, ..)| *step == 'e');
    let ended = ended
        .map(|(_, id, _)| {
            let content = talk.broker.extracted.get(id).cloned();
            (*id, content.unwrap_or_default())
        })
        .collect();
    Outcome {
        error: result.err().map(|error| format!("{error:?}")),
        ended,
        talk,
    }
}
/// Decodes without Turbo, with it, and with Turbo turned off on the way.
fn same(bytes: &[u8], password: Option<&str>, limits: Limits) -> Outcome {
    let one = decode_until(bytes, 0, password, limits, quiet());
    for until in [u64::MAX, one.talk.frames / 2] {
        let several = decode_until(bytes, until, password, limits, quiet());
        assert_eq!(one.error, several.error);
        assert_eq!(one.ended, several.ended);
        if one.error.is_none() {
            assert_eq!(one.talk.content, several.talk.content);
        }
    }
    one
}

fn content(id: usize, size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| ((i * (id + 3) + i / 251) % 256) as u8)
        .collect()
}
fn options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}
fn archive(members: &[(String, Vec<u8>, SimpleFileOptions)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content, options) in members {
        if name.ends_with('/') {
            writer.add_directory(name.clone(), *options).unwrap();
        } else {
            writer.start_file(name.clone(), *options).unwrap();
            writer.write_all(content).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}
fn files(count: usize, size: usize, options: SimpleFileOptions) -> Vec<u8> {
    let members: Vec<_> = (0..count)
        .map(|id| (format!("f{id}"), content(id, size), options))
        .collect();
    archive(&members)
}
fn opened(bytes: &[u8]) -> Archive {
    read_archive(Box::new(Cursor::new(bytes.to_vec()))).unwrap()
}
/// Where the data of a member starts, and its record in the central directory.
fn places(bytes: &[u8], index: usize) -> (usize, usize) {
    let mut archive = opened(bytes);
    let member = archive.by_index_raw(index).unwrap();
    let data = member.data_start().unwrap() as usize;
    (data, member.central_header_start() as usize)
}
/// Writes the size a member declares, in both of its headers.
fn declare(bytes: &mut [u8], index: usize, size: u32) {
    let (_, central) = places(bytes, index);
    let local = u32::from_le_bytes(bytes[central + 42..central + 46].try_into().unwrap()) as usize;
    bytes[central + 24..central + 28].copy_from_slice(&size.to_le_bytes());
    bytes[local + 22..local + 26].copy_from_slice(&size.to_le_bytes());
}

#[test]
fn members_of_every_kind_keep_their_order_and_content() {
    let stored = options().compression_method(CompressionMethod::Stored);
    let mut members = vec![("folder/".to_owned(), Vec::new(), options())];
    for (id, size) in [
        0,
        1,
        PIECE - 1,
        PIECE,
        PIECE + 1,
        MAX_BLOCK,
        MAX_BLOCK + 1,
        900_000,
    ]
    .into_iter()
    .enumerate()
    {
        for (kind, options) in [("deflated", options()), ("stored", stored)] {
            members.push((format!("folder/{kind}-{id}"), content(id, size), options));
        }
    }
    let one = same(&archive(&members), None, limits(8 << 20));
    assert_eq!(one.error, None);
    assert_eq!(one.ended.len(), members.len());
    for ((_, decoded), (_, content, _)) in one.ended.iter().zip(&members) {
        assert!(decoded == content);
    }
}

#[test]
fn a_damaged_member_among_good_ones_is_refused_in_its_turn() {
    for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
        let options = options().compression_method(method);
        let mut bytes = files(40, 80_000, options);
        // The later one is met first by some thread: the earlier one is still reported.
        for index in [12, 13, 20] {
            let (data, _) = places(&bytes, index);
            bytes[data + 40] ^= 0x55;
        }
        let one = same(&bytes, None, limits(4 << 20));
        assert!(one.error.is_some());
        assert_eq!(one.ended.len(), 12);
    }
}

#[test]
fn members_lying_about_their_size_are_refused() {
    let bytes = files(20, 80_000, options());
    for size in [0, 1, 79_999, 80_001, 1 << 20] {
        let mut bytes = bytes.clone();
        for index in 7..12 {
            declare(&mut bytes, index, size);
        }
        let one = same(&bytes, None, limits(8 << 20));
        assert!(one.error.is_some(), "{size}");
        assert_eq!(one.ended.len(), 7);
    }
    // Many small claims for a large content: nothing beyond the claims is ever kept.
    let mut bytes = files(20, 1 << 20, options());
    for index in 0..20 {
        declare(&mut bytes, index, 10);
    }
    let one = same(&bytes, None, limits(200));
    assert!(one.error.unwrap().contains("larger than its declared"));
    assert!(one.ended.is_empty());
}

#[test]
fn data_missing_at_the_end_of_the_archive_is_refused_alike() {
    let mut bytes = files(3, 80_000, options());
    let (_, central) = places(&bytes, 2);
    // The last member claims to go on past the end.
    let size = (bytes.len() as u32).to_le_bytes();
    bytes[central + 20..central + 24].copy_from_slice(&size);
    same(&bytes, None, limits(1 << 20));
    // A folder with data: it is never read.
    let folders = [
        ("a/".to_owned(), Vec::new(), options()),
        ("a/b".to_owned(), content(1, 5000), options()),
    ];
    let mut bytes = archive(&folders);
    let (_, central) = places(&bytes, 0);
    bytes[central + 20..central + 24].copy_from_slice(&size);
    same(&bytes, None, limits(1 << 20));
}

/// Each member claims the compressed bytes of all that follow. Streaming stops where its
/// content ends; reading each claim whole would multiply the reads by their number.
#[test]
fn members_claiming_the_bytes_of_others_are_not_read_whole() {
    // Noise, which Deflate cannot shorten: a claim soon exceeds the content.
    let mut noise = 1u64;
    let members: Vec<_> = (0..60)
        .map(|id| {
            let content = (0..70_000)
                .map(|_| {
                    noise = noise.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (noise >> 56) as u8
                })
                .collect();
            (format!("f{id}"), content, options())
        })
        .collect();
    let mut bytes = archive(&members);
    let (_, end) = places(&bytes, 0);
    for index in 0..59 {
        let (data, central) = places(&bytes, index);
        let claim = (end - data) as u32;
        bytes[central + 20..central + 24].copy_from_slice(&claim.to_le_bytes());
    }
    let one = decode_until(&bytes, 0, None, limits(8 << 20), quiet());
    let several = decode_until(&bytes, u64::MAX, None, limits(8 << 20), quiet());
    assert_eq!(one.error, None);
    assert_eq!(several.error, None);
    assert!(one.ended == several.ended);
    // Reads may be cut differently, never repeated.
    assert!(
        several.talk.read <= one.talk.read * 3 / 2,
        "{} {}",
        several.talk.read,
        one.talk.read
    );
    // What a member can need is still decoded ahead, at its largest.
    let stored = options().compression_method(CompressionMethod::Stored);
    for options in [
        stored,
        stored.with_aes_encryption(zip::AesMode::Aes256, "correct horse"),
    ] {
        let mut archive = opened(&files(1, 100_000, options));
        assert!(Member::admitted(&mut archive, 0).is_some());
    }
}

/// The manifest already refuses a total too large. Were it wrong, the bytes written would
/// still count together, whichever thread decoded them.
#[test]
fn written_bytes_count_together_across_threads() {
    let bytes = files(30, 100_000, options());
    let mut errors = Vec::new();
    for turbo in [false, true] {
        let mut limits = limits(100 << 20);
        limits.bytes = 1_050_000;
        let budget = ArchiveBudget::new(archive_limits(limits).unwrap());
        let mut broker = Broker::new();
        broker.sources.insert(0, Vec::new());
        let connection = Arc::new(Mutex::new(Talk {
            broker,
            until: if turbo { u64::MAX } else { 0 },
            frames: 0,
            script: quiet(),
            read: 0,
            content: Vec::new(),
        }));
        let mut archive = opened(&bytes);
        let checkpoint = || notify(&connection, Frame::new(Message::Checkpoint));
        let result = send(
            &connection,
            &mut archive,
            None,
            false,
            None,
            &budget,
            &checkpoint,
        );
        errors.push(format!("{:?}", result.unwrap_err()));
        let content = &connection.lock().unwrap().content;
        let sent: usize = content.iter().map(|(_, _, length)| length).sum();
        assert!(sent <= 1_050_000, "{sent}");
        assert_eq!(content.iter().filter(|(step, ..)| *step == 'e').count(), 10);
    }
    assert_eq!(errors[0], errors[1]);
}

#[test]
fn passwords_are_judged_alike() {
    let aes = options().with_aes_encryption(zip::AesMode::Aes256, "correct horse");
    let old = options()
        .with_deprecated_encryption(b"correct horse")
        .unwrap();
    for options in [aes, old] {
        let members: Vec<_> = (0..20)
            .map(|id| (format!("f{id}"), content(id, 80_000), options))
            .collect();
        let bytes = archive(&members);
        let allowed = limits(2 << 20);
        let good = same(&bytes, Some("correct horse"), allowed);
        assert_eq!(good.error, None);
        assert!(good.ended.iter().zip(&members).all(|(a, b)| a.1 == b.1));
        for wrong in [None, Some("wrong")] {
            let refused = same(&bytes, wrong, allowed);
            assert!(refused.error.is_some());
            assert!(refused.ended.is_empty());
        }
        // Some passwords pass the first check of the old encryption by chance.
        for guess in 0..400 {
            let guess = format!("guess {guess}");
            let one = decode_until(&bytes, 0, Some(&guess), allowed, quiet());
            let several = decode_until(&bytes, u64::MAX, Some(&guess), allowed, quiet());
            assert_eq!(one.error, several.error);
        }
        // Damage after a member the password opened: not a wrong password.
        let mut damaged = bytes.clone();
        let (data, _) = places(&damaged, 9);
        damaged[data + 60] ^= 0x55;
        let one = same(&damaged, Some("correct horse"), allowed);
        assert!(!one.error.unwrap().contains("Wrong"));
        assert_eq!(one.ended.len(), 9);
    }
}

/// The parent closes the conversation: nothing else tells the worker.
#[test]
fn a_cancellation_stops_at_the_next_frame() {
    let bytes = files(60, 200_000, options());
    // Chosen by member: how many frames keep the conversation alive depends on the load.
    let places: [fn(&Message) -> bool; 3] = [
        |message| matches!(message, Message::Begin { id: 20 }),
        |message| matches!(message, Message::Chunk { id: 30, .. }),
        |message| matches!(message, Message::End { id: 57 }),
    ];
    for (place, ended) in places.into_iter().zip([20, 30, 57]) {
        let refused = Arc::new(Mutex::new(0));
        let count = Arc::clone(&refused);
        let stop: Script = Box::new(move |_, frame| {
            let mut count = count.lock().unwrap();
            if *count > 0 || place(&frame.message) {
                *count += 1;
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "stopped"));
            }
            Ok(())
        });
        let stopped = decode_until(&bytes, u64::MAX, None, limits(16 << 20), stop);
        assert!(stopped.error.unwrap().contains("stopped"));
        assert_eq!(stopped.ended.len(), ended);
        // Nothing but the report of the failure follows.
        let refused = *refused.lock().unwrap();
        assert!(refused <= 2, "{refused}");
    }
}

#[test]
fn the_deadline_holds_while_members_are_decoded_ahead() {
    let bytes = files(40, 80_000, options());
    let mut errors = Vec::new();
    for until in [0, u64::MAX] {
        let mut limits = limits(4 << 20);
        limits.seconds = 1;
        let slow: Script = Box::new(|_, frame| {
            if matches!(frame.message, Message::Chunk { id: 5, .. }) {
                std::thread::sleep(Duration::from_millis(1100));
            }
            Ok(())
        });
        let late = decode_until(&bytes, until, None, limits, slow);
        assert_eq!(late.ended.len(), 5);
        errors.push(late.error.unwrap());
    }
    assert_eq!(errors[0], errors[1]);
}

#[test]
fn what_is_decoded_ahead_is_bounded() {
    let bytes = files(100, 1000, options());
    let mut archive = opened(&bytes);
    let board = Board::default();
    std::thread::scope(|scope| {
        let mut ahead = Ahead::new(scope, archive.metadata(), None, &board);
        let mut index = 0;
        loop {
            let member = Member::admitted(&mut archive, index).unwrap();
            assert!(ahead.staffed());
            if ahead.full(member.memory) {
                break;
            }
            ahead.push(&mut archive, member).unwrap();
            index += 1;
        }
        assert_eq!(ahead.queue.len(), ahead.threads * 2);
        assert!(ahead.started <= ahead.threads && ahead.threads <= MAX_THREADS);
    });
    let board = Board::default();
    std::thread::scope(|scope| {
        let mut ahead = Ahead::new(scope, archive.metadata(), None, &board);
        for index in 0..2 {
            let mut member = Member::admitted(&mut archive, index).unwrap();
            member.memory = AHEAD_MEMORY / 2;
            assert!(!ahead.full(member.memory));
            assert!(ahead.staffed());
            ahead.push(&mut archive, member).unwrap();
        }
        assert!(ahead.memory <= AHEAD_MEMORY);
        assert!(ahead.full(DECODER_MEMORY));
    });
    // A claim beyond the share of one member streams, without a byte reserved for it.
    let mut large = files(1, 1000, options());
    declare(&mut large, 0, MEMBER_MEMORY as u32);
    let mut archive = opened(&large);
    assert!(Member::admitted(&mut archive, 0).is_none());
}

#[test]
fn the_span_serves_nothing_outside_its_member() {
    let mut span = Span {
        start: 100,
        bytes: vec![7; 10],
        cursor: 0,
    };
    let mut output = [0; 20];
    assert!(span.read(&mut output).is_err());
    span.seek(SeekFrom::Start(104)).unwrap();
    assert_eq!(span.read(&mut output).unwrap(), 6);
    assert_eq!(span.read(&mut output).unwrap(), 0);
    span.seek(SeekFrom::Start(111)).unwrap();
    assert!(span.read(&mut output).is_err());
    assert!(span.seek(SeekFrom::End(0)).is_err());
}

/// A member decoded ahead is read whole before it begins, a streamed one after: the tests
/// above do compare two ways.
#[test]
fn members_are_decoded_ahead_only_with_turbo_and_when_worth_it() {
    let stored = options().compression_method(CompressionMethod::Stored);
    let ahead = |bytes: &[u8], until: u64| {
        let ends: Vec<_> = (0..opened(bytes).len())
            .map(|index| {
                let mut archive = opened(bytes);
                let member = archive.by_index_raw(index).unwrap();
                member.data_start().unwrap() + member.compressed_size()
            })
            .collect();
        let count = Arc::new(Mutex::new((0, 0)));
        let seen = Arc::clone(&count);
        let script: Script = Box::new(move |_, frame| {
            let (read, whole) = &mut *seen.lock().unwrap();
            match frame.message {
                // The directory comes first, and lies past every member.
                Message::ManifestEnd => *read = 0,
                Message::Read { offset, length, .. } => {
                    *read = (offset + u64::from(length)).max(*read)
                }
                Message::Begin { id } => *whole += u32::from(*read >= ends[id as usize]),
                _ => {}
            }
            Ok(())
        });
        let outcome = decode_until(bytes, until, None, limits(64 << 20), script);
        assert_eq!(outcome.error, None);
        let (_, whole) = *count.lock().unwrap();
        whole
    };
    let large = files(20, 1 << 20, stored);
    assert_eq!(ahead(&large, 0), 0);
    // The last one is streamed when the others are already sent.
    assert!(ahead(&large, u64::MAX) >= 19);
    // Alone, or too small.
    assert_eq!(ahead(&files(1, 1 << 20, stored), u64::MAX), 0);
    let quick = files(20, PIECE, stored);
    assert_eq!(ahead(&quick, u64::MAX), ahead(&quick, 0));
}
