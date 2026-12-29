//! Opens a folder in a terminal, or runs a program in one. Linux has no default terminal yet: `xdg-terminal-exec`
//! is the coming standard, and otherwise the desktop's own terminal goes first.
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// A terminal, the arguments before the folder and those before a command. Terminals that
/// hand over to a running instance ignore their working directory and need the folder as an
/// argument; an empty list stands for those that start in their working directory.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Terminal {
    program: &'static str,
    folder: &'static [&'static str],
    command: Invocation,
}

/// How a terminal is given a command to run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Invocation {
    /// Its arguments, after these.
    Arguments(&'static [&'static str]),
    /// One line a shell would split back, after these.
    Line(&'static [&'static str]),
}

const fn terminal(
    program: &'static str,
    folder: &'static [&'static str],
    command: &'static [&'static str],
) -> Terminal {
    Terminal {
        program,
        folder,
        command: Invocation::Arguments(command),
    }
}

const XDG_TERMINAL_EXEC: Terminal = terminal("xdg-terminal-exec", &[], &[]);
const PTYXIS: Terminal = terminal("ptyxis", &["--new-window", "--working-directory"], &["--"]);
const GNOME_TERMINAL: Terminal = terminal("gnome-terminal", &["--working-directory"], &["--"]);
const GNOME_CONSOLE: Terminal = terminal("kgx", &["--working-directory"], &["--"]);
const KONSOLE: Terminal = terminal("konsole", &["--workdir"], &["-e"]);
const XFCE_TERMINAL: Terminal = terminal("xfce4-terminal", &["--working-directory"], &["-x"]);
const MATE_TERMINAL: Terminal = terminal("mate-terminal", &["--working-directory"], &["-x"]);
const OTHERS: &[Terminal] = &[
    Terminal {
        program: "tilix",
        folder: &["--working-directory"],
        command: Invocation::Line(&["-e"]),
    },
    terminal("alacritty", &["--working-directory"], &["-e"]),
    terminal("kitty", &["--directory"], &[]),
    terminal("foot", &["--working-directory"], &[]),
    terminal("xterm", &[], &["-e"]),
];

/// The terminals to try under `desktop` (`XDG_CURRENT_DESKTOP`), best first.
fn terminals(desktop: &str) -> Vec<Terminal> {
    let on = |name: &str| {
        desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case(name))
    };
    let mut own = Vec::new();
    if on("KDE") {
        own.push(KONSOLE);
    }
    if on("XFCE") {
        own.push(XFCE_TERMINAL);
    }
    if on("MATE") {
        own.push(MATE_TERMINAL);
    }
    let mut list = vec![XDG_TERMINAL_EXEC];
    list.extend(own.iter().copied());
    for terminal in [
        PTYXIS,
        GNOME_CONSOLE,
        GNOME_TERMINAL,
        KONSOLE,
        XFCE_TERMINAL,
        MATE_TERMINAL,
    ] {
        if !own.contains(&terminal) {
            list.push(terminal);
        }
    }
    list.extend_from_slice(OTHERS);
    list
}

/// Starts the first terminal found, then waits for it in the background so that it does
/// not stay a zombie.
pub(super) fn open(path: &Path) -> Result<(), String> {
    // A missing working directory would pass for a missing terminal.
    std::fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    start(|terminal| {
        let mut command = Command::new(terminal.program);
        super::linux_gpu::leave_out_of(&mut command);
        in_folder(&mut command, terminal, path);
        command
    })
    .and_then(|found| {
        if found {
            Ok(())
        } else {
            Err("No terminal was found".into())
        }
    })
}

/// Runs `argv` in `folder` in a terminal, with `environment` as its whole environment.
/// False when no terminal is installed.
pub(super) fn run(
    folder: &Path,
    argv: &[OsString],
    environment: &[(OsString, OsString)],
) -> Result<bool, String> {
    start(|terminal| with_command(terminal, folder, argv, environment))
}

/// The terminal to start for `argv`, in a session of its own: what ends Oxyde's, such as
/// the terminal it was started from closing, leaves the program running.
fn with_command(
    terminal: Terminal,
    folder: &Path,
    argv: &[OsString],
    environment: &[(OsString, OsString)],
) -> Command {
    let mut command = Command::new(terminal.program);
    command
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)));
    in_folder(&mut command, terminal, folder);
    match terminal.command {
        Invocation::Arguments(before) => command.args(before).args(argv),
        Invocation::Line(before) => command.args(before).arg(line(argv)),
    };
    // SAFETY: a system call alone between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command
}

fn in_folder(command: &mut Command, terminal: Terminal, folder: &Path) {
    command.current_dir(folder).args(terminal.folder);
    if !terminal.folder.is_empty() {
        command.arg(folder);
    }
}

/// The arguments as one line, each in single quotes.
fn line(argv: &[OsString]) -> OsString {
    let mut line = Vec::new();
    for argument in argv {
        if !line.is_empty() {
            line.push(b' ');
        }
        line.push(b'\'');
        for byte in argument.as_bytes() {
            if *byte == b'\'' {
                line.extend_from_slice(b"'\\''");
            } else {
                line.push(*byte);
            }
        }
        line.push(b'\'');
    }
    OsString::from_vec(line)
}

/// Starts the first terminal found of those `prepare` builds the command of, then waits
/// for it in the background so that it does not stay a zombie.
fn start(prepare: impl Fn(Terminal) -> Command) -> Result<bool, String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    for terminal in terminals(&desktop) {
        let mut command = prepare(terminal);
        super::linux_open_files::leave_out_of(&mut command);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                return Ok(true);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", terminal.program)),
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests;
