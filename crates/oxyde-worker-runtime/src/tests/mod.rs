use std::process::Command;

const CHILD: &str = "OXYDE_RUNTIME_TEST_CHILD";

fn subprocess() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "tests::worker_lifetime", "--nocapture"]);
    command.stdout(std::process::Stdio::null());
    command
}

#[cfg(windows)]
#[test]
fn worker_lifetime() {
    if let Ok(mode) = std::env::var(CHILD) {
        use windows::Win32::UI::HiDpi::*;
        crate::initialize_preview_worker().unwrap();
        // Re-enter with DPI awareness already set.
        crate::initialize_preview_worker().unwrap();
        assert_eq!(
            unsafe { GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext()) },
            DPI_AWARENESS_PER_MONITOR_AWARE
        );
        if mode == "failure" {
            crate::finish_failed_worker_shutdown().unwrap();
        } else {
            crate::finish_archive_worker_shutdown().unwrap();
        }
        panic!("TerminateProcess returned");
    }
    for (mode, expected) in [("success", 0), ("failure", 1)] {
        let status = subprocess().env(CHILD, mode).status().unwrap();
        assert_eq!(status.code(), Some(expected));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn worker_lifetime() {
    use std::io::{Read, Write};
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::Duration;

    if std::env::var_os(CHILD).is_some() {
        crate::initialize_preview_worker().unwrap();
        let mut bytes = [0; 4];
        std::io::stdin().read_exact(&mut bytes).unwrap();
        std::io::stderr().write_all(&bytes).unwrap();
        // The watchdog must stop even a decoder that never touches stdin again.
        std::thread::sleep(Duration::from_secs(5));
        return;
    }
    let mut child = subprocess()
        .env(CHILD, "watch")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"ping").unwrap();
    let mut output = child.stderr.take().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = [0; 4];
        output.read_exact(&mut bytes).unwrap();
        let _ = sender.send(bytes);
    });
    let reply = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(&reply, b"ping");
    assert!(child.try_wait().unwrap().is_none());
    drop(input);
    assert_eq!(child.wait().unwrap().signal(), Some(9));
    crate::finish_archive_worker_shutdown().unwrap();
}
