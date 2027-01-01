use super::*;
use crate::utils::archive_io_protocol::{
    encode_memory, with_worker_executable_for_tests, Entry, Format, Limits, Quality,
};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc;

fn worker() -> PathBuf {
    super::super::archive_workers::ArchiveWorkers::from_env().io
}

fn limits() -> Limits {
    Limits {
        entries: 10,
        bytes: 16 * 1024 * 1024,
        depth: 64,
        seconds: 120,
        decoded: 16 * 1024 * 1024,
    }
}

fn entry(size: u64) -> Entry {
    Entry {
        id: 0,
        name: "école.txt".into(),
        directory: false,
        size,
        mode: 0o644,
        modified: None,
        created: None,
        accessed: None,
        special: None,
        extras: None,
    }
}

/// Runs the real encoder over one file and returns the archive it wrote.
fn encoded(
    format: Format,
    content: &[u8],
    controls: &dyn Fn() -> io::Result<Control>,
) -> io::Result<Vec<u8>> {
    let operation = Operation::Encode {
        format,
        quality: Quality::Fast,
        entries: 1,
        output_limit: 64 * 1024 * 1024,
        memory: encode_memory(format),
        password: None,
        comment: Vec::new(),
        limits: limits(),
    };
    let output = RefCell::new(Vec::new());
    let mut handler = |frame: Frame| {
        frame.validate()?;
        let ack = Frame::new(Message::Ack {
            pause: false,
            turbo: false,
        });
        Ok(match frame.message {
            Message::Source { .. } => Frame::new(Message::Entry {
                entry: entry(content.len() as u64),
            }),
            Message::Read {
                source,
                offset,
                length,
            } => {
                let start = offset as usize;
                Frame::data(
                    Message::Bytes { source, offset },
                    content[start..start + length as usize].to_vec(),
                )
            }
            Message::Write { offset } => {
                let mut output = output.borrow_mut();
                let end = offset as usize + frame.data.len();
                if output.len() < end {
                    output.resize(end, 0);
                }
                output[offset as usize..end].copy_from_slice(&frame.data);
                ack
            }
            _ => ack,
        })
    };
    run_in(
        &worker(),
        operation,
        controls,
        &mut handler,
        Duration::from_secs(60),
    )?;
    Ok(output.into_inner())
}

fn free() -> io::Result<Control> {
    Ok(Control::default())
}

#[test]
fn the_worker_encodes_and_decodes_through_the_parent_alone() {
    let content: Vec<u8> = (0..1_500_000u32).map(|value| (value % 251) as u8).collect();
    for format in [
        Format::Zip,
        Format::SevenZip,
        Format::Tar,
        Format::TarZst,
        Format::TarGz,
        Format::TarXz,
        Format::TarBz2,
        Format::TarLz4,
    ] {
        let archive = encoded(format, &content, &free).unwrap();
        let operation = Operation::Decode {
            format,
            source_size: archive.len() as u64,
            selected: None,
            stream_name: None,
            volumes: Vec::new(),
            manifest_only: false,
            repeats: false,
            last_names: false,
            skips: false,
            extras: false,
            password: None,
            limits: limits(),
        };
        let mut restored = Vec::new();
        let finished = Cell::new(false);
        let mut handler = |frame: Frame| {
            frame.validate()?;
            match frame.message {
                Message::Read {
                    source,
                    offset,
                    length,
                } => {
                    let start = offset as usize;
                    return Ok(Frame::data(
                        Message::Bytes { source, offset },
                        archive[start..start + length as usize].to_vec(),
                    ));
                }
                Message::Chunk { .. } => restored.extend_from_slice(&frame.data),
                Message::Finished => finished.set(true),
                _ => {}
            }
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        };
        run_in(
            &worker(),
            operation,
            &free,
            &mut handler,
            Duration::from_secs(60),
        )
        .unwrap();
        assert!(finished.get(), "{format:?}");
        assert!(restored == content, "{format:?}");
    }
}

#[test]
fn a_confirmed_pause_stops_effects_and_does_not_count_against_the_deadline() {
    let started = Instant::now();
    let controls = || {
        Ok(Control {
            paused: started.elapsed() < Duration::from_millis(400),
            ..Control::default()
        })
    };
    let archive = encoded(Format::Tar, b"contenu", &controls).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert!(!archive.is_empty());
}

#[test]
fn a_pause_longer_than_the_worker_limit_resumes_wherever_it_lands() {
    const PAUSE: Duration = Duration::from_millis(3500);
    let content = vec![7; 256 * 1024 + 13];
    for format in [Format::Zip, Format::TarZst, Format::SevenZip] {
        let archive = encoded(format, &content, &free).unwrap();
        let since = Cell::new(None::<Instant>);
        let mut restored = Vec::new();
        run_in(
            &worker(),
            Operation::Decode {
                format,
                source_size: archive.len() as u64,
                selected: None,
                stream_name: None,
                volumes: Vec::new(),
                manifest_only: false,
                repeats: false,
                last_names: false,
                skips: false,
                extras: false,
                password: None,
                limits: Limits {
                    seconds: 3,
                    ..limits()
                },
            },
            &|| {
                Ok(Control {
                    paused: since.get().is_some_and(|at| at.elapsed() < PAUSE),
                    ..Control::default()
                })
            },
            &mut |frame: Frame| {
                if let Message::Read {
                    source,
                    offset,
                    length,
                } = frame.message
                {
                    // Held from the first content request on, not from a checkpoint.
                    since.set(since.get().or(Some(Instant::now())));
                    let start = offset as usize;
                    return Ok(Frame::data(
                        Message::Bytes { source, offset },
                        archive[start..start + length as usize].to_vec(),
                    ));
                }
                restored.extend_from_slice(&frame.data);
                Ok(Frame::new(Message::Ack {
                    pause: false,
                    turbo: false,
                }))
            },
            Duration::from_secs(30),
        )
        .unwrap();
        assert!(since.get().unwrap().elapsed() >= PAUSE);
        assert!(restored == content, "{format:?}");
    }
}

#[test]
fn cancellation_ends_the_session_as_interrupted() {
    let error = encoded(Format::Tar, b"contenu", &|| {
        Ok(Control {
            cancelled: true,
            ..Control::default()
        })
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    let calls = Cell::new(0);
    let late = || {
        calls.set(calls.get() + 1);
        Ok(Control {
            cancelled: calls.get() > 3,
            ..Control::default()
        })
    };
    assert_eq!(
        encoded(Format::Zip, &[7; 1024], &late).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

fn extracted(
    archive: &[u8],
    question: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    limit: Duration,
) -> io::Result<Vec<u8>> {
    extracted_by(archive, question, limit, &|| ())
}

/// Extracts `archive`. With `question`, asks one at the first block of content, told to the
/// first of them, and goes on once the second gives the answer.
/// `received` is told of each block.
fn extracted_by(
    archive: &[u8],
    question: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    limit: Duration,
    received: &dyn Fn(),
) -> io::Result<Vec<u8>> {
    let operation = Operation::Decode {
        format: Format::Tar,
        source_size: archive.len() as u64,
        selected: None,
        stream_name: None,
        volumes: Vec::new(),
        manifest_only: false,
        repeats: false,
        last_names: false,
        skips: false,
        extras: false,
        password: None,
        limits: limits(),
    };
    let (asked, answered) = (Cell::new(false), Cell::new(question.is_none()));
    let started = Instant::now();
    let controls = || {
        if let Some((_, answer)) = question.as_ref().filter(|_| asked.get()) {
            answered.set(answered.get() || answer.try_recv().is_ok());
        }
        Ok(Control {
            paused: asked.get() && !answered.get(),
            cancelled: started.elapsed() >= limit,
            ..Control::default()
        })
    };
    let mut content = Vec::new();
    let mut handler = |frame: Frame| match frame.message {
        Message::Read {
            source,
            offset,
            length,
        } => Ok(Frame::data(
            Message::Bytes { source, offset },
            archive[offset as usize..][..length as usize].to_vec(),
        )),
        Message::Chunk { .. } => {
            content.extend_from_slice(&frame.data);
            received();
            if let Some((asking, _)) = question.as_ref().filter(|_| !asked.replace(true)) {
                asking.send(()).unwrap();
                return Err(crate::utils::archive_io_protocol::held());
            }
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        }
        _ => Ok(Frame::new(Message::Ack {
            pause: false,
            turbo: false,
        })),
    };
    with_worker_executable_for_tests(&worker(), || run(operation, false, &controls, &mut handler))?;
    Ok(content)
}

const LONG: Duration = Duration::from_secs(60);
/// The tests that ask share the two places there are.
static ASKING: Mutex<()> = Mutex::new(());

#[test]
fn one_other_operation_starts_while_one_waits_for_its_answer() {
    let _alone = ASKING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let content = vec![7; 300_000];
    let archive = encoded(Format::Tar, &content, &free).unwrap();
    std::thread::scope(|scope| {
        let ask = || {
            let ((asking, asked), (answer, answered)) = (mpsc::channel(), mpsc::channel());
            let question = Some((asking, answered));
            let extraction = scope.spawn(|| extracted(&archive, question, LONG));
            asked.recv_timeout(LONG).unwrap();
            (extraction, answer)
        };
        let first = ask();
        let meanwhile = extracted(&archive, None, Duration::from_secs(20));
        assert!(meanwhile.unwrap() == content);
        // A second one keeps its place: no third adds its memory to theirs.
        let second = ask();
        let third = extracted(&archive, None, Duration::from_millis(300));
        assert_eq!(third.unwrap_err().kind(), io::ErrorKind::Interrupted);
        for (extraction, answer) in [first, second] {
            answer.send(()).unwrap();
            assert!(extraction.join().unwrap().unwrap() == content);
        }
        let last = extracted(&archive, None, LONG);
        assert!(last.unwrap() == content);
    });
}

/// The parent asked a question, it did not fail.
#[test]
fn a_worker_that_fails_after_a_question_is_told_as_such() {
    let _alone = ASKING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let archive = encoded(Format::Tar, &vec![7; 8_000_000], &free).unwrap();
    let ((asking, asked), (answer, answered)) = (mpsc::channel(), mpsc::channel());
    answer.send(()).unwrap();
    let blocks = Cell::new(0);
    let result = extracted_by(&archive, Some((asking, answered)), LONG, &|| {
        blocks.set(blocks.get() + 1);
        if blocks.get() == 2 {
            // What this thread started: its sandbox, and the worker inside.
            let children = |of: &str| {
                let path = format!("/proc/{of}/children");
                let children = std::fs::read_to_string(path).unwrap_or_default();
                let children = children.split_whitespace().map(str::to_owned);
                children.collect::<Vec<_>>()
            };
            let mut workers = children("thread-self");
            let mut index = 0;
            while let Some(worker) = workers.get(index) {
                workers.extend(children(&format!("{worker}/task/{worker}")));
                index += 1;
            }
            let killed = std::process::Command::new("kill")
                .arg("-9")
                .args(workers)
                .status();
            assert!(killed.unwrap().success());
            // Until its pipes are closed: the answer to this block then fails.
            std::thread::sleep(Duration::from_millis(300));
        }
    });
    assert!(blocks.get() >= 2);
    asked.try_recv().unwrap();
    assert_eq!(
        result.unwrap_err().to_string(),
        crate::models::error::ArchiveProcessingFailure.to_string()
    );
}

/// A worker that does what the parent would never allow it to.
fn hostile(script: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("oxyde-hostile-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("worker");
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn decode_with(executable: &Path, deadline: Duration) -> io::Result<Duration> {
    let operation = Operation::Decode {
        format: Format::Tar,
        source_size: 0,
        selected: None,
        stream_name: None,
        volumes: Vec::new(),
        manifest_only: false,
        repeats: false,
        last_names: false,
        skips: false,
        extras: false,
        password: None,
        limits: limits(),
    };
    run_in(
        executable,
        operation,
        &free,
        &mut |_| {
            Ok(Frame::new(Message::Ack {
                pause: false,
                turbo: false,
            }))
        },
        deadline,
    )
}

#[test]
fn a_silent_worker_runs_out_of_time_and_garbage_or_a_crash_is_refused() {
    let silent = hostile("exec sleep 30");
    let error = decode_with(&silent, Duration::from_millis(300)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    let garbage = hostile("head -c 4096 /dev/urandom");
    assert!(decode_with(&garbage, Duration::from_secs(10)).is_err());
    let crash = hostile("exit 3");
    assert!(decode_with(&crash, Duration::from_secs(10)).is_err());
    for path in [silent, garbage, crash] {
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
