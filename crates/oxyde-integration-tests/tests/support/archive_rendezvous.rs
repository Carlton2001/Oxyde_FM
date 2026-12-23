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
        password: None,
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
