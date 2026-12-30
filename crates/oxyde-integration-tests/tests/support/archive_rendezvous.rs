//! Each frame of the real worker is where the parent pauses or stops it.
use super::*;

const NAME: &str = "école_日本語.txt";
/// Longer than the worker takes to send its next frame.
const STEP: Duration = Duration::from_millis(25);

fn decode_operation(format: Format, size: usize) -> Operation {
    Operation::Decode {
        format,
        source_size: size as u64,
        selected: Some(NAME.into()),
        stream_name: None,
        volumes: Vec::new(),
        manifest_only: false,
        repeats: false,
        last_names: false,
        skips: false,
        password: None,
        extras: false,
        limits: limits(),
    }
}

fn read(bytes: &[u8], frame: &Frame) -> Option<Frame> {
    let Message::Read {
        source: 0,
        offset,
        length,
    } = frame.message
    else {
        return None;
    };
    Some(Frame::data(
        Message::Bytes { source: 0, offset },
        bytes[offset as usize..offset as usize + length as usize].to_vec(),
    ))
}

#[test]
fn a_pause_at_any_frame_holds_that_frame_and_loses_nothing() {
    let _slot = slot();
    let content: Vec<u8> = (0..(256 * 1024 + 13))
        .map(|i| ((i * 29 + i / 257) % 256) as u8)
        .collect();
    for format in [Format::Zip, Format::Tar] {
        let bytes = encoded(format, Quality::Fast);
        let last = std::cell::Cell::new(None::<Instant>);
        let mut state = ExtractionState::new(limits(), Some(NAME), true).unwrap();
        let mut extracted = Vec::new();
        let mut effects = 0u32;
        windows_archive_io_worker::run_in(
            &built_binary::path("oxyde-archive-io-worker"),
            decode_operation(format, bytes.len()),
            &|| {
                Ok(Control {
                    paused: last.get().is_some_and(|at| at.elapsed() < STEP),
                    ..Control::default()
                })
            },
            &mut |frame| {
                // Paused after every effect: the next one waits for the resumption.
                assert!(last.get().is_none_or(|at| at.elapsed() >= STEP));
                effects += 1;
                let reply = match read(&bytes, &frame) {
                    Some(reply) => reply,
                    None => {
                        if !matches!(frame.message, Message::Decoded { .. }) {
                            state.accept(&frame)?;
                        }
                        extracted.extend_from_slice(&frame.data);
                        noop(frame)?
                    }
                };
                last.set(Some(Instant::now()));
                Ok(reply)
            },
            Duration::from_secs(30),
        )
        .unwrap();
        assert!(effects > 6 && state.finished());
        assert_eq!(extracted, content);
    }
}

#[test]
fn cancelling_between_two_blocks_stops_before_the_next_effect() {
    let _slot = slot();
    let bytes = encoded(Format::Tar, Quality::Fast);
    let cancelled = std::cell::Cell::new(None::<Instant>);
    let error = windows_archive_io_worker::run_in(
        &built_binary::path("oxyde-archive-io-worker"),
        decode_operation(Format::Tar, bytes.len()),
        &|| {
            Ok(Control {
                cancelled: cancelled.get().is_some(),
                ..Control::default()
            })
        },
        &mut |frame| {
            assert!(cancelled.get().is_none(), "effect after cancellation");
            if matches!(frame.message, Message::Chunk { .. }) {
                cancelled.set(Some(Instant::now()));
            }
            match read(&bytes, &frame) {
                Some(reply) => Ok(reply),
                None => noop(frame),
            }
        },
        Duration::from_secs(30),
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(cancelled.get().unwrap().elapsed() < Duration::from_secs(2));
}

/// The worker's own time limit, and a pause longer than it.
const WORKER_LIMIT: u64 = 3;
const LONG_PAUSE: Duration = Duration::from_millis(3500);

/// Runs `operation` and pauses it for `LONG_PAUSE` right after its first `held` request.
fn run_with_a_long_pause(
    mut operation: Operation,
    held: fn(&Message) -> bool,
    handler: &mut dyn FnMut(Frame) -> io::Result<Frame>,
) {
    match &mut operation {
        Operation::Decode { limits, .. } | Operation::Encode { limits, .. } => {
            limits.seconds = WORKER_LIMIT
        }
    }
    let since = std::cell::Cell::new(None::<Instant>);
    windows_archive_io_worker::run_in(
        &built_binary::path("oxyde-archive-io-worker"),
        operation,
        &|| {
            Ok(Control {
                paused: since.get().is_some_and(|at| at.elapsed() < LONG_PAUSE),
                ..Control::default()
            })
        },
        &mut |frame| {
            let holds = since.get().is_none() && held(&frame.message);
            let reply = handler(frame)?;
            if holds {
                since.set(Some(Instant::now()));
            }
            Ok(reply)
        },
        Duration::from_secs(30),
    )
    .unwrap();
    assert!(since.get().unwrap().elapsed() >= LONG_PAUSE);
}

#[test]
fn a_pause_longer_than_the_worker_limit_resumes_wherever_it_lands() {
    let _slot = slot();
    for format in [Format::Zip, Format::TarZst, Format::SevenZip] {
        let bytes = encoded(format, Quality::Fast);
        let mut state = ExtractionState::new(limits(), Some(NAME), true).unwrap();
        run_with_a_long_pause(
            decode_operation(format, bytes.len()),
            |message| matches!(message, Message::Read { .. }),
            &mut |frame| {
                if let Some(reply) = read(&bytes, &frame) {
                    return Ok(reply);
                }
                if !matches!(frame.message, Message::Decoded { .. }) {
                    state.accept(&frame)?;
                }
                noop(frame)
            },
        );
        assert!(state.finished(), "{format:?}");
    }
    let content = vec![7; 256 * 1024 + 13];
    run_with_a_long_pause(
        encode_operation(Format::Zip, Quality::Fast),
        |message| matches!(message, Message::Read { .. }),
        &mut |frame| match frame.message {
            Message::Source { id: 0 } => Ok(Frame::new(Message::Entry {
                entry: entry(content.len() as u64),
            })),
            _ => read(&content, &frame).map_or_else(|| noop(frame), Ok),
        },
    );
}
