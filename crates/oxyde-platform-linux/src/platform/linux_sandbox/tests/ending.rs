//! What is left of a worker once Oxyde lets it go: nothing, whatever it did.
use super::super::linux_worker::Worker;
use super::*;
use std::time::{Duration, Instant};

type Confine = fn(&Path, Profile, Option<Source>) -> io::Result<Launch>;

/// Both ways of confining, or the only one that works here.
fn ways() -> Vec<(&'static str, Confine)> {
    let mut ways: Vec<(&'static str, Confine)> = vec![("alone", without_bubblewrap)];
    if available() {
        ways.push(("bubblewrap", bubblewrap));
    }
    ways
}

/// Starts `program`, a Python program that finds `marker` among its arguments: the
/// processes of this worker are known by it.
fn worker(confine: Confine, program: &str, marker: &str) -> Worker {
    let launch = confine(Path::new("/usr/bin/python3"), Profile::Codec, None).unwrap();
    Worker::begin(launch, 1 << 30, |command, _| {
        command.args(["-I", "-c", program, marker]);
    })
    .unwrap()
}

fn marker() -> String {
    format!("oxyde-ending-{}", uuid::Uuid::new_v4())
}

/// The processes whose command line holds `marker`: bubblewrap's own, then the worker's.
fn processes(marker: &str) -> Vec<i32> {
    let holds = |pid: &i32| {
        std::fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|line| String::from_utf8_lossy(&line).contains(marker))
    };
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(holds)
        .collect()
}

fn left(marker: &str) -> Vec<i32> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let left = processes(marker);
        if left.is_empty() || Instant::now() >= deadline {
            return left;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Ends what a failed test left, so that the machine does not keep it.
fn assert_ended(way: &str, marker: &str) {
    let left = left(marker);
    for &pid in &left {
        // SAFETY: a plain system call, on processes of this test.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    assert!(left.is_empty(), "{way}: {} processes left", left.len());
}

fn python() -> bool {
    let there = Path::new("/usr/bin/python3").exists();
    if !there {
        eprintln!("skipped: Python is missing");
    }
    there
}

fn ready(worker: &mut Worker) {
    let mut byte = [0];
    let deadline = Instant::now() + Duration::from_secs(20);
    worker.read_exact(&mut byte, deadline).unwrap();
}

#[test]
fn a_worker_that_ignores_its_end_is_ended() {
    if !python() {
        return;
    }
    for (way, confine) in ways() {
        let marker = marker();
        let program = "import os, time; os.write(1, b'r'); time.sleep(30)";
        let mut worker = worker(confine, program, &marker);
        ready(&mut worker);
        assert!(!processes(&marker).is_empty());
        drop(worker);
        assert_ended(way, &marker);
    }
}

#[test]
fn a_worker_let_go_while_it_starts_leaves_nothing() {
    if !python() {
        return;
    }
    for (way, confine) in ways() {
        let marker = marker();
        for wait in 0..40 {
            let worker = worker(confine, "import time; time.sleep(30)", &marker);
            std::thread::sleep(Duration::from_micros(wait * 250));
            drop(worker);
        }
        assert_ended(way, &marker);
    }
}

/// Its other processes, even in a session of their own, end with it: while it runs, and
/// after it has ended by itself.
#[test]
fn a_worker_takes_its_processes_with_it() {
    if !python() {
        return;
    }
    if seccomp::filter_without_sockets().is_none() {
        eprintln!("skipped: libseccomp is missing");
        return;
    }
    for (way, confine) in ways() {
        for ending in ["time.sleep(30)", "os._exit(0)"] {
            let marker = marker();
            let program = format!(
                "
import os, sys, time
for leave in (os.setsid, lambda: os.setpgid(0, 0), lambda: None):
    if os.fork() == 0:
        try: leave()
        except OSError: pass
        os.write(1, b'r')
        os.close(1)
        time.sleep(30)
        os._exit(0)
os.close(1)
{ending}"
            );
            let mut worker = worker(confine, &program, &marker);
            for _ in 0..3 {
                ready(&mut worker);
            }
            // Let go of as a PDF session is, once it has had time to end by itself.
            worker.finish(Duration::from_millis(300));
            assert_ended(way, &marker);
        }
    }
}

/// No terminal to type into, and no signal meant for Oxyde's own group.
#[test]
fn a_worker_has_a_session_of_its_own_without_a_terminal() {
    if !python() {
        return;
    }
    let own = std::process::id() as i32;
    // SAFETY: plain system calls.
    let session = |pid| unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
    for (way, confine) in ways() {
        let marker = marker();
        let program = "
import os, sys, time
try: os.open('/dev/tty', os.O_RDWR); os.write(1, b't')
except OSError: os.write(1, b'n')
time.sleep(30)";
        let mut worker = worker(confine, program, &marker);
        let mut terminal = [0];
        let deadline = Instant::now() + Duration::from_secs(20);
        worker.read_exact(&mut terminal, deadline).unwrap();
        assert_eq!(terminal, *b"n", "{way}");
        let found = processes(&marker);
        let (leader, group) = session(found[0]);
        assert_eq!(leader, group, "{way}");
        assert_ne!(leader, session(own).0, "{way}");
        for pid in found {
            assert_eq!(session(pid), (leader, group), "{way}");
        }
        drop(worker);
        assert_ended(way, &marker);
    }
}

/// A pool's thread ends when idle: the document it opened goes on.
#[test]
fn a_worker_outlives_the_thread_that_started_it() {
    if !python() {
        return;
    }
    for (way, confine) in ways() {
        let marker = marker();
        let program = "
import os
os.read(0, 1)
os.write(1, os.read(0, 1))
os.read(0, 1)";
        let started = marker.clone();
        let started = std::thread::spawn(move || worker(confine, program, &started));
        let mut worker = started.join().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        worker.send(b"a").unwrap();
        let mut answer = [0];
        let deadline = Instant::now() + Duration::from_secs(20);
        worker.read_exact(&mut answer, deadline).unwrap();
        assert_eq!(answer, *b"a", "{way}");
        drop(worker);
        assert_ended(way, &marker);
    }
}

/// Started as Oxyde starts it, a worker has its limits from its first instruction.
#[test]
fn a_worker_is_limited_as_soon_as_it_runs() {
    if !python() {
        return;
    }
    let filtered = seccomp::filter().is_some();
    for (way, confine) in ways() {
        let program = "
import resource
try: status = dict(line.split(':', 1) for line in open('/proc/self/status'))
except PermissionError: status = {}
print(resource.getrlimit(resource.RLIMIT_DATA), status.get('NoNewPrivs', '1').strip(),
      status.get('Seccomp', '2').strip())
try: bytearray(2 << 30); print('allocated')
except MemoryError: print('refused')";
        let mut worker = worker(confine, program, &marker());
        let deadline = Instant::now() + Duration::from_secs(20);
        let text = String::from_utf8(worker.read_to_end(4096, deadline).unwrap()).unwrap();
        let limit = 1u64 << 30;
        let seccomp = if filtered { "2" } else { "0" };
        assert_eq!(
            text,
            format!("({limit}, {limit}) 1 {seccomp}\nrefused\n"),
            "{way}"
        );
    }
}
