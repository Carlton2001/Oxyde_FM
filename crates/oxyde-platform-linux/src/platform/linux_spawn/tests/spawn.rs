use super::*;
use rustix::process::{waitpid, WaitOptions, WaitStatus};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn shell(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script, "name", "an argument"]);
    command
}

fn status(started: &Started) -> WaitStatus {
    let (_, status) = waitpid(Some(started.pid), WaitOptions::empty())
        .unwrap()
        .unwrap();
    status
}

/// What the program wrote, once it has ended by itself.
fn output(mut started: Started) -> String {
    let mut text = String::new();
    started.output.read_to_string(&mut text).unwrap();
    assert!(status(&started).exited());
    text
}

#[test]
fn a_program_receives_its_arguments_its_input_and_its_own_variables_alone() {
    let mut command = shell("read line; echo \"$1, $line, $GIVEN, ${HOME-none}\" ; echo lost >&2");
    command.env("GIVEN", "a = b");
    let mut started = start(&command, &mut []).unwrap();
    started.input.write_all(b"typed\n").unwrap();
    assert_eq!(output(started), "an argument, typed, a = b, none\n");
}

#[test]
fn a_program_that_cannot_start_says_why_and_leaves_nothing() {
    let missing = Command::new("/oxyde/missing");
    let error = start(&missing, &mut []).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let missing = Command::new("oxyde-missing");
    let error = start(&missing, &mut []).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let refused = Command::new("/etc/passwd");
    let error = start(&refused, &mut []).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
}

/// As a hostile archive could name one of its files.
#[test]
fn a_null_character_is_refused() {
    let refused = |command: &Command| {
        let error = start(command, &mut []).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    };
    refused(&Command::new("tr\0ue"));
    refused(Command::new("true").arg("a\0b"));
    refused(Command::new("true").env("A", "a\0b"));
}

/// The process has a memory of its own once it runs its program, and none of its settings
/// reaches Oxyde.
#[test]
fn steps_run_in_their_order_and_change_the_new_process_alone() {
    let own = rustix::process::getsid(None).unwrap();
    let mut steps: Vec<Step> = vec![
        Box::new(|| {
            rustix::process::setsid()?;
            Ok(())
        }),
        // Refused to a process that already leads its group.
        Box::new(|| match rustix::process::setsid() {
            Err(rustix::io::Errno::PERM) => Ok(()),
            _ => Err(io::Error::from_raw_os_error(libc::EDOM)),
        }),
    ];
    let started = start(&shell("read line"), &mut steps).unwrap();
    let session = rustix::process::getsid(Some(started.pid)).unwrap();
    assert_eq!(session, started.pid);
    assert_eq!(rustix::process::getsid(None).unwrap(), own);
    drop(started.input);
    waitpid(Some(started.pid), WaitOptions::empty()).unwrap();
}

#[test]
fn a_step_that_fails_starts_nothing() {
    let mark = tempfile::NamedTempFile::new().unwrap();
    let mut command = shell("echo started > \"$MARK\"");
    command.env("MARK", mark.path());
    let mut steps: Vec<Step> = vec![Box::new(|| Err(io::Error::from_raw_os_error(libc::EDOM)))];
    let error = start(&command, &mut steps).err().unwrap();
    assert_eq!(error.raw_os_error(), Some(libc::EDOM));
    assert_eq!(std::fs::read(mark.path()).unwrap(), b"");
}

/// Rust ignores the signal of closed pipes, and this thread blocks every signal during the
/// start: neither reaches the program, nor lasts here.
#[test]
fn a_program_receives_its_signals() {
    let mut command = Command::new("cat");
    command.arg("/proc/self/status");
    let text = output(start(&command, &mut []).unwrap());
    let mask = |text: &str, name: &str| {
        let line = text.lines().find(|line| line.starts_with(name)).unwrap();
        u64::from_str_radix(line.split_whitespace().last().unwrap(), 16).unwrap()
    };
    assert_eq!(mask(&text, "SigBlk"), 0, "{text}");
    let own = std::fs::read_to_string("/proc/thread-self/status").unwrap();
    let closed_pipes = 1 << (libc::SIGPIPE - 1);
    let ignored = mask(&own, "SigIgn");
    assert_eq!(ignored & closed_pipes, closed_pipes, "{own}");
    assert_eq!(mask(&text, "SigIgn"), ignored & !closed_pipes, "{text}");
    assert_eq!(mask(&own, "SigBlk"), 0, "{own}");
}

/// Standard streams apart, a program sees no descriptor of Oxyde.
#[test]
fn no_descriptor_reaches_the_program() {
    let open = std::fs::File::open("/proc/self/status").unwrap();
    // As a library may leave it.
    rustix::io::fcntl_setfd(&open, rustix::io::FdFlags::empty()).unwrap();
    let text = output(start(&shell("echo /proc/self/fd/*"), &mut []).unwrap());
    let numbers: Vec<_> = text
        .split_whitespace()
        .filter_map(|path| path.rsplit('/').next()?.parse::<u32>().ok())
        // The shell lists its folder through one more.
        .filter(|&number| number > 3)
        .collect();
    assert!(numbers.is_empty(), "{text}");
}

/// Many at once, from threads that allocate meanwhile.
#[test]
fn threads_start_programs_together() {
    let begun = Instant::now();
    std::thread::scope(|scope| {
        for thread in 0..8 {
            scope.spawn(move || {
                for turn in 0..25 {
                    let expected = format!("{thread} {turn}");
                    let mut command = shell("echo \"$SENT\"");
                    command.env("SENT", &expected);
                    let text = output(start(&command, &mut []).unwrap());
                    assert_eq!(text.trim_end(), expected);
                }
            });
        }
    });
    assert!(begun.elapsed() < Duration::from_secs(60));
}
