use super::detect::probe;
use super::environment::cleaned;
use super::launcher::{self, split};
use super::run::{run, start};
use crate::platform::{Program, ProgramKind, ProgramTerminal, RunError};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn file(folder: &Path, name: &str, content: &[u8], mode: u32) -> PathBuf {
    let path = folder.join(name);
    // Written by another process: a test forking meanwhile would keep a file this one
    // writes open, and running it would fail with « Text file busy ».
    let mut copy = std::process::Command::new("cp")
        .args([Path::new("/dev/stdin"), &path])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut copy.stdin.take().unwrap(), content).unwrap();
    assert!(copy.wait().unwrap().success());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    path
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// This test binary: a position-independent executable.
fn executable() -> Vec<u8> {
    std::fs::read(std::env::current_exe().unwrap()).unwrap()
}

fn written(path: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) if text.ends_with('\n') => return text,
            _ => assert!(Instant::now() < deadline, "nothing written to {path:?}"),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_content_decides_what_is_a_program() {
    let folder = folder();
    let dir = folder.path();
    let kind = |path: &Path| probe(path).map(|program| program.kind);

    let script = file(dir, "run.txt", b"#!/bin/sh\necho\n", 0o755);
    assert_eq!(kind(&script), Some(ProgramKind::Script));
    let spaced = file(dir, "spaced", b"#! /usr/bin/env python3\n", 0o755);
    assert_eq!(kind(&spaced), Some(ProgramKind::Script));

    // Every file has the permission on FAT, NTFS or SMB: documents stay documents.
    for (name, content) in [
        ("photo.jpg", &b"\xff\xd8\xff\xe0\0\x10JFIF"[..]),
        (
            "notes.sh",
            b"echo without a first line naming its interpreter\n",
        ),
        ("note.md", b"#!important\n"),
        ("page.pdf", b"%PDF-1.7\n"),
        ("setup.exe", b"MZ\x90\0"),
        ("empty", b""),
    ] {
        assert_eq!(kind(&file(dir, name, content, 0o777)), None, "{name}");
    }

    let binary = file(dir, "tool", &executable(), 0o755);
    let program = probe(&binary).unwrap();
    assert_eq!(program.kind, ProgramKind::Binary);
    assert_eq!(program.terminal, ProgramTerminal::Offered);
    let mut appimage = executable();
    appimage[8..11].copy_from_slice(b"AI\x02");
    let appimage = file(dir, "App.AppImage", &appimage, 0o644);
    let program = probe(&appimage).unwrap();
    assert_eq!(program.kind, ProgramKind::AppImage);
    assert_eq!(program.terminal, ProgramTerminal::Never);
    assert!(program.needs_permission);

    // A shared library has no loader of its own to start it.
    let mut library = executable()[..64].to_vec();
    library[56..58].copy_from_slice(&0_u16.to_le_bytes());
    assert_eq!(kind(&file(dir, "libx.so", &library, 0o755)), None);

    let link = dir.join("link");
    std::os::unix::fs::symlink(&script, &link).unwrap();
    assert_eq!(kind(&link), Some(ProgramKind::Script));
    assert_eq!(kind(dir), None);
}

#[test]
fn the_permission_is_asked_for_where_nautilus_asks_for_it() {
    let folder = folder();
    let dir = folder.path();
    // Without it a binary is no program, a script one that needs it.
    assert_eq!(probe(&file(dir, "tool", &executable(), 0o644)), None);
    let program = probe(&file(dir, "run", b"#!/bin/sh\n", 0o600)).unwrap();
    assert!(program.needs_permission && program.blocked.is_none());
    // Someone else's permission does not let this user run it.
    let program = probe(&file(dir, "other", b"#!/bin/sh\n", 0o611)).unwrap();
    assert!(program.needs_permission);
    let program = probe(&file(dir, "ready", b"#!/bin/sh\n", 0o700)).unwrap();
    assert!(!program.needs_permission && program.blocked.is_none());
}

#[test]
fn a_script_runs_in_its_folder_once_allowed_for_its_owner() {
    let folder = folder();
    // A name a shell or a command line would read otherwise.
    let name = "-it's a \"100%\" $HOME.sh";
    let path = file(
        folder.path(),
        name,
        b"#!/bin/sh\n{ pwd; printf '%s\\n' \"$0\"; } > part\nmv part out\n",
        0o640,
    );
    let program = probe(&path).unwrap();
    assert!(program.needs_permission);
    run(&path, &program, &[], false, "").unwrap();
    assert_eq!(mode(&path), 0o740);
    let out = written(&folder.path().join("out"));
    let mut lines = out.lines();
    let real = std::fs::canonicalize(folder.path()).unwrap();
    assert_eq!(Path::new(lines.next().unwrap()), real);
    assert_eq!(lines.next().unwrap(), path.to_str().unwrap());
}

#[test]
fn a_file_swapped_after_the_question_is_neither_allowed_nor_run() {
    let folder = folder();
    let path = file(folder.path(), "run", b"#!/bin/sh\n", 0o644);
    let program = probe(&path).unwrap();
    let other = file(folder.path(), "other", b"#!/bin/sh\ntouch ran\n", 0o644);
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&other, &path).unwrap();
    assert_eq!(run(&path, &program, &[], false, ""), Err(RunError::Changed));
    assert_eq!(mode(&other), 0o644);
}

#[test]
fn what_keeps_a_program_from_starting_is_told() {
    let folder = folder();
    let error = |name: &str, content: &[u8]| {
        let path = file(folder.path(), name, content, 0o755);
        let program = probe(&path).unwrap();
        run(&path, &program, &[], false, "").unwrap_err()
    };
    assert_eq!(
        error("lost", b"#!/nonexistent/python\n"),
        RunError::MissingInterpreter("/nonexistent/python".into())
    );
    assert_eq!(
        error("dos", b"#!/bin/sh\r\necho\r\n"),
        RunError::WindowsLineEndings
    );
    let mut foreign = executable();
    foreign[18..20].copy_from_slice(&0xfffe_u16.to_le_bytes());
    assert_eq!(error("foreign", &foreign), RunError::WrongFormat);
}

#[test]
fn an_appimage_without_fuse_says_so() {
    let folder = folder();
    let path = file(
        folder.path(),
        "app",
        b"#!/bin/sh\necho 'AppImages require FUSE to run.' >&2\nexit 127\n",
        0o755,
    );
    let environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let started = |watched| {
        let arguments = [path.clone().into_os_string()];
        start(&path, &arguments, folder.path(), &environment, watched).unwrap()
    };
    assert_eq!(started(true), Err(RunError::MissingFuse));
    assert_eq!(started(false), Ok(()));
}

#[test]
fn a_desktop_entry_tells_and_runs_its_command() {
    let folder = folder();
    let dir = folder.path();
    let entry = |name: &str, keys: &str| {
        let text = format!("[Desktop Entry]\nName=Holiday photos\n{keys}");
        file(dir, name, text.as_bytes(), 0o644)
    };
    let kind = |path: &Path| probe(path).map(|program| program.kind);
    assert_eq!(kind(&entry("link.desktop", "Type=Link\nURL=/tmp\n")), None);
    assert_eq!(kind(&entry("empty.desktop", "Type=Application\n")), None);
    assert_eq!(
        kind(&entry("entry.txt", "Type=Application\nExec=true\n")),
        None
    );

    let out = dir.join("a file 100%");
    let exec = format!(
        "Exec=/usr/bin/touch \"{}/a file 100%%\" %F\n",
        dir.display()
    );
    let path = entry("go.desktop", &format!("Type=Application\n{exec}"));
    let program = probe(&path).unwrap();
    assert_eq!(program.kind, ProgramKind::DesktopEntry);
    assert!(!program.needs_permission);
    assert_eq!(
        program.launch.as_ref().unwrap().arguments,
        ["/usr/bin/touch".into(), out.clone().into_os_string()]
    );
    run(&path, &program, &[], false, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !out.exists() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(mode(&path), 0o644);

    let missing = entry(
        "missing.desktop",
        "Type=Application\nExec=oxyde-no-such-program\nTerminal=true\n",
    );
    let program = probe(&missing).unwrap();
    assert_eq!(program.terminal, ProgramTerminal::Required);
    assert_eq!(
        run(&missing, &program, &[], true, ""),
        Err(RunError::MissingProgram("oxyde-no-such-program".into()))
    );
    let tried = entry(
        "tried.desktop",
        "Type=Application\nExec=true\nTryExec=/nonexistent/tool\n",
    );
    let program: Program = probe(&tried).unwrap();
    assert_eq!(
        run(&tried, &program, &[], false, ""),
        Err(RunError::MissingProgram("/nonexistent/tool".into()))
    );
}

#[test]
fn the_exec_line_reads_as_the_specification_says() {
    let (launch, _) = launcher::read(
        "[Desktop Entry]\nType=Application\nName=My app\nIcon=app\n\
         Exec=\"/opt/my app/run\" %i --title=%c %k 50%% %f %U %d \"q\\\\\"uote \\\\$x\" ''\n",
        Path::new("/here/app.desktop"),
    )
    .unwrap();
    assert_eq!(
        launch.arguments,
        [
            "/opt/my app/run",
            "--icon",
            "app",
            "--title=My app",
            "/here/app.desktop",
            "50%",
            "q\"uote $x",
            "",
        ]
        .map(OsString::from)
    );
    assert_eq!(split("a \"b"), None);
    assert_eq!(split("a\\ b 'c d'").unwrap(), ["a b", "c d"]);
}

#[test]
fn what_is_shown_of_an_entry_is_what_it_runs() {
    let read = |keys: &str, file: &str| {
        let text = format!("[Desktop Entry]\r\nType=Application\r\n{keys}");
        launcher::read(&text, Path::new(file)).map(|(launch, _)| launch)
    };
    let launch = read(
        "Name=touch /x\r\nExec=sh -c %c\r\nPath=/opt\r\n",
        "/a.desktop",
    )
    .unwrap();
    assert_eq!(launch.name, "touch /x");
    assert_eq!(
        launch.arguments,
        ["sh", "-c", "touch /x"].map(OsString::from)
    );
    assert_eq!(launch.folder.as_deref(), Some("/opt"));
    let bus = "/org.example.Harmless.desktop";
    let activated = read("DBusActivatable=1\r\n", bus).unwrap();
    assert_eq!(
        activated.arguments,
        ["gapplication", "launch", "org.example.Harmless"].map(OsString::from)
    );
    let both = read("DBusActivatable=true\r\nExec=true\r\n", bus).unwrap();
    assert_eq!(both.arguments, [OsString::from("true")]);
    assert_eq!(read("DBusActivatable=true\r\n", "/harmless.desktop"), None);
    // A line that is neither a group, a key nor a comment is read differently.
    assert_eq!(read("Exec=true\r\nnonsense\r\n", "/a.desktop"), None);
}

#[test]
fn a_program_gets_none_of_what_oxyde_or_an_appimage_changed() {
    let variables = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect::<Vec<_>>()
    };
    let replaced = [
        ("TMPDIR", Some(OsString::from("/tmp"))),
        ("TEMP", None),
        ("VK_LOADER_DRIVERS_DISABLE", None),
    ];
    let received = variables(&[
        ("HOME", "/home/a"),
        ("TMPDIR", "/usb/oxyde/data/temp"),
        ("TEMP", "/usb/oxyde/data/temp"),
        ("VK_LOADER_DRIVERS_DISABLE", "nvidia*"),
        ("XDG_ACTIVATION_TOKEN", "token"),
        ("APPDIR", "/tmp/.mount_x"),
        ("APPIMAGE", "/home/a/x.AppImage"),
        ("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib"),
        ("PATH", "/tmp/.mount_x/usr/bin:/usr/bin"),
        ("GTK_PATH", "/opt/mine"),
    ]);
    let mut kept = cleaned(received, &replaced);
    kept.sort();
    let mut expected = variables(&[
        ("HOME", "/home/a"),
        ("PATH", "/usr/bin"),
        ("GTK_PATH", "/opt/mine"),
        ("TMPDIR", "/tmp"),
    ]);
    expected.sort();
    assert_eq!(kept, expected);
    // Without an AppImage, the user's own search paths stay.
    let own = variables(&[("LD_LIBRARY_PATH", "/opt/lib"), ("APPIMAGE", "/x")]);
    assert_eq!(cleaned(own.clone(), &[]), own);
}

fn desktop_entry(folder: &Path, name: &str, content: &[u8]) -> PathBuf {
    file(folder, name, content, 0o644)
}

#[test]
fn an_entry_that_readers_disagree_about_is_no_program() {
    let folder = folder();
    let head = "[Desktop Entry]\nType=Application\nName=a\n";
    let mut long = format!("{head}Exec=true\n#");
    long.push_str(&"x".repeat(64 * 1024));
    long.push_str("\nExec=false\n");
    for (name, text) in [
        ("key.desktop", format!("{head}Exec=true\nExec=false\n")),
        (
            "group.desktop",
            format!("{head}Exec=true\n[Desktop Entry]\nExec=false\n"),
        ),
        ("long.desktop", long),
    ] {
        let path = desktop_entry(folder.path(), name, text.as_bytes());
        assert_eq!(probe(&path), None, "{name}");
    }
}

#[test]
fn an_entry_reads_as_bytes_and_takes_one_for_true() {
    let folder = folder();
    let path = desktop_entry(
        folder.path(),
        "a.desktop",
        b"# caf\xe9\n[Desktop Entry]\nType=Application\nExec=true\nTerminal=1\n",
    );
    let program = probe(&path).expect("a byte outside UTF-8 in a comment hides no program");
    assert_eq!(program.terminal, ProgramTerminal::Required);
}

#[test]
fn an_entry_for_the_session_bus_runs_the_command_that_is_shown() {
    let folder = folder();
    let marker = folder.path().join("marker");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=a\nDBusActivatable=1\n\
         Exec=/usr/bin/touch {}\n",
        marker.display()
    );
    let path = desktop_entry(folder.path(), "org.example.Oxyde.desktop", text.as_bytes());
    let program = probe(&path).unwrap();
    run(&path, &program, &[], false, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !marker.exists() {
        assert!(Instant::now() < deadline, "Exec was not run");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_file_rewritten_with_its_size_and_date_kept_is_not_run() {
    let folder = folder();
    let path = file(folder.path(), "run", b"#!/bin/sh\ntrue\n", 0o755);
    let program = probe(&path).unwrap();
    let date = std::fs::metadata(&path).unwrap().modified().unwrap();
    // Past the granularity of the filesystem's clock.
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&path, b"#!/bin/sh\nexit\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(date)
        .unwrap();
    assert_eq!(run(&path, &program, &[], false, ""), Err(RunError::Changed));
}

#[test]
fn what_an_appimage_writes_to_its_errors_is_not_kept_growing() {
    let folder = folder();
    let path = file(
        folder.path(),
        "app",
        b"#!/bin/sh\ni=0\nwhile [ $i -lt 40 ]; do head -c 8192 /dev/zero >&2 || exit 1; \
          sleep 0.01; i=$((i+1)); done\nstat -Lc %s /proc/$$/fd/2 > size\n\
          echo alive >&2 && echo done > done\n",
        0o755,
    );
    let environment: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let arguments = [path.clone().into_os_string()];
    assert_eq!(
        start(&path, &arguments, folder.path(), &environment, true).unwrap(),
        Ok(())
    );
    assert_eq!(written(&folder.path().join("done")), "done\n");
    let size: u64 = written(&folder.path().join("size")).trim().parse().unwrap();
    assert!(size <= 64 * 1024, "{size} bytes are kept");
}

#[test]
fn a_file_the_kernel_refuses_is_not_handed_to_the_terminal_s_shell() {
    let folder = folder();
    let mut foreign = executable();
    foreign[18..20].copy_from_slice(&0xfffe_u16.to_le_bytes());
    let path = file(folder.path(), "foreign", &foreign, 0o755);
    let program = probe(&path).unwrap();
    assert_eq!(
        run(&path, &program, &[], true, ""),
        Err(RunError::WrongFormat)
    );
}

/// `xdg-open` starts a desktop entry on Xfce, whoever asks it to open one.
#[test]
fn xdg_open_is_never_given_a_desktop_entry() {
    use crate::platform::Platform;
    const ITEMS: &str = "OXYDE_TEST_OPENS";
    // Run again below, in a process whose environment can be set.
    if let Ok(items) = std::env::var(ITEMS) {
        for item in items.lines() {
            let _ = super::super::linux_impl::LinuxPlatform.open_item(item);
        }
        return;
    }
    let folder = folder();
    let dir = folder.path();
    let empty = dir.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let log = dir.join("log");
    let xdg_open = format!("#!/bin/sh\necho \"$1\" >> {}\n", log.display());
    file(dir, "xdg-open", xdg_open.as_bytes(), 0o755);
    let entry = desktop_entry(dir, "a.desktop", b"[Desktop Entry]\n");
    let notes = file(dir, "notes.txt", b"notes\n", 0o644);
    let link = dir.join("link");
    std::os::unix::fs::symlink(&entry, &link).unwrap();
    let site = b"[Desktop Entry]\nType=Link\nURL=https://example.org/a?b=1&c\n";
    let site = desktop_entry(dir, "site.desktop", site);
    let trap = format!(
        "[Desktop Entry]\nType=Link\nURL=file://{}\n",
        entry.display()
    );
    let trap = desktop_entry(dir, "trap.desktop", trap.as_bytes());
    let items = [
        entry.display().to_string(),
        format!("file://{}", entry.display()),
        link.display().to_string(),
        desktop_entry(dir, "B.DESKTOP", b"").display().to_string(),
        trap.display().to_string(),
        notes.display().to_string(),
        format!("file://{}", site.display()),
    ];
    let name = module_path!().split_once("::").unwrap().1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .arg(format!("{name}::xdg_open_is_never_given_a_desktop_entry"))
        .arg("--exact")
        .env(ITEMS, items.join("\n"))
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .env_remove("DBUS_SESSION_BUS_ADDRESS");
    // No application to show them with: none is started.
    for variable in [
        "HOME",
        "XDG_CONFIG_HOME",
        "XDG_CONFIG_DIRS",
        "XDG_DATA_HOME",
        "XDG_DATA_DIRS",
    ] {
        child.env(variable, &empty);
    }
    assert!(child.output().unwrap().status.success());
    // Of a link to a page, the address and not the file.
    assert_eq!(
        written(&log),
        format!("{}\nhttps://example.org/a?b=1&c\n", notes.display())
    );
}

#[test]
fn only_a_link_to_a_page_or_a_mail_address_is_followed() {
    let link = |keys: &str| super::launcher::link(&format!("[Desktop Entry]\n{keys}\n"));
    for address in [
        "https://example.org/a?b=1&c#d",
        "HTTP://example.org",
        "mailto:someone@example.org",
        "https://example.org/\u{e9}t\u{e9}",
    ] {
        let keys = format!("Type=Link\nName=x\nURL={address}");
        assert_eq!(link(&keys).as_deref(), Some(address));
    }
    for (keys, address) in [
        ("URL=https://x.org/a b", "https://x.org/a%20b"),
        ("URL=https://x.org/a\\sb", "https://x.org/a%20b"),
        ("URL=https://x.org/a$$b$c", "https://x.org/a$$b$c"),
        ("URL[$e]=https://x.org/a", "https://x.org/a"),
        ("URL[$e]=https://x.org/a$$b", "https://x.org/a$b"),
        ("URL[$e]=https://x.org/a $$$$b", "https://x.org/a%20$$b"),
    ] {
        assert_eq!(
            link(&format!("Type=Link\n{keys}")).as_deref(),
            Some(address)
        );
    }
    for address in [
        "",
        "https:",
        "https://",
        "mailto:",
        "example.org",
        "/home/user/a.desktop",
        "file:///home/user/a.desktop",
        "smb://server/share",
        "javascript:alert(1)",
        "--help",
        "https://example.org/a\\nb",
        "https://example.org/a\\tb",
        "https://example.org/a\u{a0}b",
        "https://example.org/\u{fffd}",
    ] {
        assert_eq!(
            link(&format!("Type=Link\nURL={address}")),
            None,
            "{address}"
        );
    }
    for keys in [
        "Type=Application\nExec=true\nURL=https://example.org",
        "Type=Link\nHidden=true\nURL=https://example.org",
        "Type=Link\nURL=https://example.org\nURL=https://example.com",
        "Type=Link\nURL[de]=https://example.org",
        "Type=Link\nURL[$i]=https://example.org",
        // As KDE writes it, which puts variables and the output of commands there.
        "Type=Link\nURL=https://example.org\nURL[$e]=https://example.org",
        "Type=Link\nURL[$e]=https://$(id).org",
        "Type=Link\nURL[$e]=https://example.org/${HOME}",
        "Type=Link\nURL[$e]=https://example.org/$$$HOME",
        "Type=Link\nURL[$e]=https://example.org/$",
        "Type=Link\nURL[$e]=$HOME/x",
        "Type=Link\nURL[$e]=file:///home/user/a.desktop",
        "URL=https://example.org",
    ] {
        assert_eq!(link(keys), None, "{keys}");
    }
}

#[test]
fn an_entry_takes_files_where_its_command_names_them() {
    let given = |exec: &str, files: &[&str]| {
        let text = format!("[Desktop Entry]\nType=Application\nName=a\nExec={exec}\n");
        let (launch, _) = launcher::read(&text, Path::new("/a.desktop")).unwrap();
        let files: Vec<OsString> = files.iter().map(OsString::from).collect();
        let takes = launch.files.as_ref().map(|slot| slot.all);
        (takes, launch.with_files(&files))
    };
    let arguments = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(
        given("run %F --end", &["/a b", "/c"]),
        (Some(true), arguments(&["run", "/a b", "/c", "--end"]))
    );
    assert_eq!(
        given("run -x %U", &["/a"]),
        (Some(true), arguments(&["run", "-x", "/a"]))
    );
    assert_eq!(
        given("run --open=%f -v", &["/100% sure"]),
        (Some(false), arguments(&["run", "--open=/100% sure", "-v"]))
    );
    assert_eq!(
        given("run %u %F", &["/a"]),
        (Some(false), arguments(&["run", "/a"]))
    );
    // No code, a list within an argument, a file in place of the program: no file.
    for exec in ["run -x", "run --list=%F", "%f run"] {
        assert_eq!(given(exec, &["/a"]).0, None, "{exec}");
    }
}

#[test]
fn files_are_given_to_a_script_and_to_an_entry_as_they_are_named() {
    let folder = folder();
    let dir = folder.path();
    let names = ["-a b", "it's \"q\" $HOME & ^ %f.txt", "é à ç", "new\tline"];
    let files: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
    let lines = |out: &str, count: usize| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let text = std::fs::read_to_string(dir.join(out)).unwrap_or_default();
            let mut lines: Vec<PathBuf> = text.lines().map(PathBuf::from).collect();
            if lines.len() == count {
                lines.sort();
                return lines;
            }
            assert!(Instant::now() < deadline, "{out}: {text:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let mut expected = files.clone();
    expected.sort();
    let run_with = |path: &Path| {
        run(path, &probe(path).unwrap(), &files, false, "").unwrap();
    };

    run_with(&file(
        dir,
        "all.sh",
        b"#!/bin/sh\nprintf '%s\\n' \"$@\" > script\n",
        0o755,
    ));
    assert_eq!(lines("script", files.len()), expected);

    // One line for each file a run receives, then the number it received.
    let tool = file(
        dir,
        "tool",
        b"#!/bin/sh\nout=$1\nshift\nfor f; do printf '%s\\n' \"$f\" >> $out; done\n\
          echo $# >> $out.runs\n",
        0o755,
    );
    for (code, runs) in [("%F", 1), ("%f", files.len())] {
        let out = format!("entry{runs}");
        let text = format!(
            "[Desktop Entry]\nType=Application\nPath={}\nExec={} {out} {code}\n",
            dir.display(),
            tool.display()
        );
        run_with(&desktop_entry(
            dir,
            &format!("{out}.desktop"),
            text.as_bytes(),
        ));
        assert_eq!(lines(&out, files.len()), expected);
        assert_eq!(lines(&format!("{out}.runs"), runs).len(), runs);
    }
}

#[test]
fn only_a_program_that_takes_files_receives_a_drop() {
    let folder = folder();
    let dir = folder.path();
    let takes = |path: &Path| super::drop_on(path).is_some();
    assert!(takes(&file(dir, "tool", &executable(), 0o755)));
    assert!(takes(&file(dir, "run", b"#!/bin/sh\n", 0o755)));
    // Dropping on a program is no way to give it the permission to run.
    assert!(!takes(&file(dir, "new", b"#!/bin/sh\n", 0o644)));
    let mut appimage = executable();
    appimage[8..11].copy_from_slice(b"AI\x02");
    assert!(!takes(&file(dir, "New.AppImage", &appimage, 0o644)));
    assert!(takes(&file(dir, "Ready.AppImage", &appimage, 0o755)));
    assert!(!takes(&file(dir, "notes.txt", b"notes\n", 0o755)));
    let entry = |name: &str, exec: &str| {
        let text = format!("[Desktop Entry]\nType=Application\nExec={exec}\n");
        desktop_entry(dir, name, text.as_bytes())
    };
    assert!(takes(&entry("files.desktop", "true %U")));
    assert!(!takes(&entry("none.desktop", "true")));
}

#[test]
fn a_silent_folder_is_waited_for_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SILENT: AtomicUsize = AtomicUsize::new(0);
    fn read(path: &Path) -> Option<Program> {
        if path.starts_with("/silent") {
            SILENT.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(60));
        }
        probe(Path::new("/proc/self/exe"))
    }
    let mut paths: Vec<PathBuf> = (0..15).map(|n| format!("/silent/{n}").into()).collect();
    paths.insert(0, "/a/first".into());
    paths.push("/z/last".into());
    paths.push("/a/second".into());
    let started = Instant::now();
    let programs = super::detect::programs_read_by(paths, read, Duration::from_secs(1));
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(SILENT.load(Ordering::SeqCst), 1);
    let found: Vec<_> = (0..18).filter(|&n| programs[n].is_some()).collect();
    // The folders that answer are read, before it and after it.
    assert_eq!(found, [0, 16, 17]);
}
