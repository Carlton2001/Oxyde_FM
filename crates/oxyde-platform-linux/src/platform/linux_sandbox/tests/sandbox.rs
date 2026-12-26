use super::*;

fn opened(path: &Path) -> Source<'_> {
    Source {
        path: Some(path),
        file: File::open(path).unwrap(),
    }
}

/// Runs a shell script in the sandbox of `profile`, given `source` open.
fn run(profile: Profile, source: Option<&Path>, script: &str) -> std::process::Output {
    let source = source.map(|path| opened(path));
    let mut launch = command(Path::new("/usr/bin/sh"), profile, source).unwrap();
    launch.command.arg("-c").arg(script).arg("sandbox");
    if let Some(source) = &launch.source {
        launch.command.arg(source);
    }
    launch.command.stdin(Stdio::null()).output().unwrap()
}

#[test]
fn a_worker_reads_its_document_and_nothing_else_of_the_user() {
    if !available() {
        eprintln!("skipped: bubblewrap is unusable here");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let document = directory.path().join("report.pdf");
    std::fs::write(&document, b"%PDF-1.7 only this").unwrap();
    std::fs::write(directory.path().join("secret.txt"), b"private").unwrap();
    let script = format!(
        "cat \"$1\"; echo; ls /oxyde; test -e '{}' && echo visible",
        directory.path().join("secret.txt").display()
    );
    let output = run(Profile::Document, Some(&document), &script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "%PDF-1.7 only this\nsource.pdf\n",
        "{output:?}"
    );
}

#[test]
fn a_worker_has_no_network_namespace_or_debugger() {
    if !available() || seccomp::filter().is_none() || !Path::new("/usr/bin/python3").exists() {
        eprintln!("skipped: bubblewrap, libseccomp or Python is missing");
        return;
    }
    let script = "python3 -I -c '
import ctypes, errno, os, socket
for family in (socket.AF_INET, socket.AF_INET6, socket.AF_NETLINK):
    try: socket.socket(family); print(\"socket\", family)
    except OSError as error: assert error.errno == errno.EAFNOSUPPORT, error
socket.socket(socket.AF_UNIX).close()
libc = ctypes.CDLL(None, use_errno=True)
assert libc.unshare(0x10000000) == -1 and ctypes.get_errno() == errno.EPERM
assert libc.ptrace(16, 1, 0, 0) == -1 and ctypes.get_errno() == errno.EPERM
print(\"confined\")'";
    let output = run(Profile::Video, None, script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "confined\n",
        "{output:?}"
    );
}

#[test]
fn only_the_player_reaches_the_sound_server() {
    if !available() {
        eprintln!("skipped: bubblewrap is unusable here");
        return;
    }
    let Some(runtime) = dirs::runtime_dir().filter(|runtime| runtime.join("pulse/native").exists())
    else {
        eprintln!("skipped: no sound server");
        return;
    };
    let script = format!(
        "test -S '{}' && echo sound",
        runtime.join("pulse/native").display()
    );
    assert_eq!(run(Profile::Player, None, &script).stdout, b"sound\n");
    assert_eq!(run(Profile::Video, None, &script).stdout, b"");
}

#[test]
fn a_codec_worker_sees_no_font_and_no_file_of_the_user() {
    if !available() {
        eprintln!("skipped: bubblewrap is unusable here");
        return;
    }
    let home = dirs::home_dir().unwrap();
    let script = format!("ls -A /oxyde 2>/dev/null; test -e '{}' && echo home; test -e /etc/fonts && echo fonts; echo done", home.display());
    let output = run(Profile::Codec, None, &script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "done\n",
        "{output:?}"
    );
}

/// Runs a shell script as a worker runs where bubblewrap cannot, given `source` open.
fn run_without_bubblewrap(
    profile: Profile,
    source: Option<&Path>,
    script: &str,
) -> std::process::Output {
    let source = source.map(|path| opened(path));
    let mut launch = without_bubblewrap(Path::new("/usr/bin/sh"), profile, source).unwrap();
    launch.command.arg("-c").arg(script).arg("sandbox");
    if let Some(source) = &launch.source {
        launch.command.arg(source);
    }
    launch.command.stdin(Stdio::null()).output().unwrap()
}

#[test]
fn without_bubblewrap_a_worker_still_reads_its_document_and_nothing_else() {
    if landlock::Ruleset::new().is_none() {
        eprintln!("skipped: Landlock is unavailable");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let document = directory.path().join("report.pdf");
    std::fs::write(&document, b"only this").unwrap();
    let secret = directory.path().join("secret.txt");
    std::fs::write(&secret, b"private").unwrap();
    let written = directory.path().join("written");
    let script = format!(
        "cat \"$1\"; echo; cat '{0}' 2>/dev/null && echo read; ls '{1}' 2>/dev/null && echo listed; \
         (: > '{2}') 2>/dev/null && echo created; (: > \"$1\") 2>/dev/null && echo truncated; \
         cat /proc/self/status 2>/dev/null && echo proc; \
         echo end > /dev/null && echo device",
        secret.display(), directory.path().display(), written.display());
    let output = run_without_bubblewrap(Profile::Codec, Some(&document), &script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "only this\ndevice\n",
        "{output:?}"
    );
    assert!(!written.exists());
    assert_eq!(std::fs::read(&document).unwrap(), b"only this");
}

#[test]
fn without_bubblewrap_a_codec_opens_no_socket_at_all() {
    if seccomp::filter_without_sockets().is_none() || !Path::new("/usr/bin/python3").exists() {
        eprintln!("skipped: libseccomp or Python is missing");
        return;
    }
    let script = "python3 -I -c '
import errno, socket
for family in (socket.AF_UNIX, socket.AF_INET):
    try: socket.socket(family); print(\"socket\", family)
    except OSError as error: assert error.errno == errno.EAFNOSUPPORT, error
print(\"refused\")'";
    let output = run_without_bubblewrap(Profile::Codec, None, script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "refused\n",
        "{output:?}"
    );
}

#[test]
fn the_probe_runs_a_program_in_the_sandbox_workers_receive() {
    let program = true_program().unwrap();
    let launch = bubblewrap(&program, Profile::Codec, Some(opened(&program)));
    // Where bubblewrap runs at all, the probe and a worker's launch agree.
    if let Ok(mut launch) = launch {
        let worked = launch
            .command
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        assert_eq!(available(), worked);
    }
}

#[test]
fn without_bubblewrap_a_codec_cannot_clone_into_a_user_namespace() {
    if seccomp::filter_without_sockets().is_none() || !Path::new("/usr/bin/python3").exists() {
        eprintln!("skipped: libseccomp or Python is missing");
        return;
    }
    // CLONE_FS makes the kernel refuse the call with EINVAL: without the filter, no process
    // starts either. clone3 is 435 on both architectures.
    let script = "python3 -I -c '
import ctypes, errno, os
libc = ctypes.CDLL(None, use_errno=True)
clone = {\"x86_64\": 56, \"aarch64\": 220}[os.uname().machine]
assert libc.syscall(clone, 0x10000000 | 0x200, 0, 0, 0, 0) == -1 and ctypes.get_errno() == errno.EPERM, ctypes.get_errno()
assert libc.syscall(435, 0, 0) == -1 and ctypes.get_errno() == errno.ENOSYS, ctypes.get_errno()
print(\"refused\")'";
    let output = run_without_bubblewrap(Profile::Codec, None, script);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "refused\n",
        "{output:?}"
    );
}

#[test]
fn the_probe_runs_true_under_its_own_name() {
    // A multicall coreutils, as NixOS and uutils install it, fails as `coreutils`.
    let program = true_program().unwrap();
    assert_eq!(program.file_name(), Some(std::ffi::OsStr::new("true")));
    assert!(program.is_absolute(), "{program:?}");
}

#[test]
fn only_store_entries_of_a_search_path_reach_the_workers() {
    let path = std::ffi::OsStr::new(
        "/nix/store/a-gst/lib:/home/user/lib::/gnu/store/b-poppler/lib:/usr/lib",
    );
    assert_eq!(
        store_entries(path).as_deref(),
        Some(std::ffi::OsStr::new(
            "/nix/store/a-gst/lib:/gnu/store/b-poppler/lib"
        ))
    );
    assert_eq!(
        store_entries(std::ffi::OsStr::new("/usr/lib64:/opt/lib")),
        None
    );
    assert_eq!(store_entries(std::ffi::OsStr::new("")), None);
}

#[test]
fn a_worker_opens_a_document_without_a_name() {
    use std::io::Write;
    type Confine = fn(&Path, Profile, Option<Source>) -> io::Result<Launch>;
    let mut ways: Vec<Confine> = Vec::new();
    if available() {
        ways.push(bubblewrap);
    }
    if landlock::Ruleset::new().is_some() {
        ways.push(without_bubblewrap);
    }
    for confine in ways {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"copy ").unwrap();
        let source = Source { path: None, file };
        let mut launch = confine(Path::new("/usr/bin/sh"), Profile::Player, Some(source)).unwrap();
        let source = launch.source.clone().unwrap();
        // Each opening reads it from its start.
        let script = "cat \"$1\" \"$1\"; test -e /oxyde && echo bound; echo done";
        let command = launch.command.args(["-c", script, "sandbox"]).arg(source);
        let output = command.stdin(Stdio::null()).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "copy copy done\n",
            "{output:?}"
        );
    }
}
