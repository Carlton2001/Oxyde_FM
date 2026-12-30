//! Running a program once agreed: in its folder, in a session of its own, without input,
//! reaped when it ends.
use super::detect::{self, Elf};
use super::environment::{self, Environment};
use crate::platform::{Launch, Program, ProgramKind, RunError};
use percent_encoding::percent_decode_str;
use rustix::fs::{MemfdFlags, Mode};
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

/// How long an AppImage has to say that it cannot start.
const AT_ONCE: Duration = Duration::from_secs(3);
/// Keeps the first 64 KiB of an AppImage's standard error and drops the rest.
const DRAIN: &str = "dd bs=4096 count=16 2>/dev/null; exec cat >/dev/null";
const PLAIN_TEXT: &str = "text/plain";
/// The errno of a probe that could not be traced, which `execve` never gives.
const UNTRACED: i32 = libc::ENOTRECOVERABLE;
/// Runs the arguments after the prompt, then waits for Enter so their output stays. An
/// interrupt ends the program, not the wait.
const IN_TERMINAL: &str = "oxyde_prompt=$1\nshift\ntrap : INT\n\"$@\"\n\
                           printf '\\n%s ' \"$oxyde_prompt\"\nread -r _";

/// Runs `program`, the file at `path`, with `files` it was given.
pub(in crate::platform) fn run(
    path: &Path,
    program: &Program,
    files: &[PathBuf],
    terminal: bool,
    closing_prompt: &str,
) -> Result<(), RunError> {
    let file = unchanged(path, program)?;
    if program.blocked.is_some() {
        return Err(RunError::NotAllowed);
    }
    if program.needs_permission {
        allow(&file, path)?;
    }
    drop(file);
    let folder = path.parent().unwrap_or(Path::new("/"));
    let arguments = std::iter::once(path)
        .chain(files.iter().map(PathBuf::as_path))
        .map(|path| path.as_os_str().to_owned())
        .collect::<Vec<_>>();
    match program.kind {
        ProgramKind::DesktopEntry => {
            let read = program.launch.as_ref().ok_or(RunError::Changed)?;
            launch(read, files, terminal, closing_prompt)
        }
        _ if terminal => in_terminal(folder, arguments, closing_prompt),
        kind => start(
            path,
            &arguments,
            folder,
            &environment::of_program(),
            kind == ProgramKind::AppImage,
        )
        .map_err(|error| refused(error, path))?,
    }
}

/// The file asked about, or `Changed`.
fn unchanged(path: &Path, program: &Program) -> Result<File, RunError> {
    let file = detect::open(path).ok_or(RunError::Changed)?;
    let metadata = file.metadata().map_err(|_| RunError::Changed)?;
    if detect::stamp(&metadata) != program.stamp {
        return Err(RunError::Changed);
    }
    Ok(file)
}

/// Gives the owner the permission to run the held file, whatever `path` names by now.
fn allow(file: &File, path: &Path) -> Result<(), RunError> {
    let mode = file
        .metadata()
        .map_err(|error| RunError::Other(error.to_string()))?
        .permissions()
        .mode()
        & 0o7777;
    rustix::fs::fchmod(file, Mode::from_raw_mode(mode | 0o100))
        .map_err(|_| RunError::PermissionNotKept)?;
    if detect::may_execute(path) {
        Ok(())
    } else {
        Err(RunError::PermissionNotKept)
    }
}

/// Starts `program`, reporting what the kernel refuses. `Command` alone would hand a file
/// of an unknown format to `/bin/sh`. `traced`, it stops once loaded, before it runs.
fn spawn(
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
    environment: &Environment,
    errors: Option<io::PipeWriter>,
    traced: bool,
) -> io::Result<Child> {
    let text = |bytes: Vec<u8>| CString::new(bytes).map_err(io::Error::other);
    // Never run by `Command` itself: the closure below execs or fails.
    let mut command = Command::new(program);
    let program = text(program.as_os_str().as_bytes().to_vec())?;
    let arguments = arguments
        .iter()
        .map(|argument| text(argument.as_bytes().to_vec()))
        .collect::<io::Result<Vec<_>>>()?;
    let variables = environment
        .iter()
        .map(|(name, value)| {
            let mut variable = name.clone().into_vec();
            variable.push(b'=');
            variable.extend_from_slice(value.as_bytes());
            text(variable)
        })
        .collect::<io::Result<Vec<_>>>()?;
    // Built here: the child, forked from a process with threads, must not allocate.
    let pointers = |list: &[CString]| -> Vec<usize> {
        list.iter()
            .map(|text| text.as_ptr() as usize)
            .chain([0])
            .collect()
    };
    let argv = pointers(&arguments);
    let envp = pointers(&variables);
    command
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors.map_or_else(Stdio::null, Stdio::from));
    super::super::linux_open_files::leave_out_of(&mut command);
    // SAFETY: system calls alone between fork and exec, on strings the closure owns.
    unsafe {
        command.pre_exec(move || {
            let _ = &arguments;
            let _ = &variables;
            libc::setsid();
            if traced && libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0) == -1 {
                return Err(io::Error::from_raw_os_error(UNTRACED));
            }
            libc::execve(program.as_ptr(), argv.as_ptr().cast(), envp.as_ptr().cast());
            Err(io::Error::last_os_error())
        });
    }
    command.spawn()
}

/// Spawns a program that lives on its own. `watched`, the start of an AppImage's standard
/// error is kept, to tell that FUSE is missing.
pub(super) fn start(
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
    environment: &Environment,
    watched: bool,
) -> io::Result<Result<(), RunError>> {
    let (drain, errors) = watched.then(|| drain(environment)).flatten().unzip();
    let child = spawn(program, arguments, folder, environment, errors, false)?;
    let Some(drain) = drain else {
        reap(child);
        return Ok(Ok(()));
    };
    Ok(match watch(child) {
        Some(status) if !status.success() => {
            if drain.said("fuse") {
                Err(RunError::MissingFuse)
            } else {
                Ok(())
            }
        }
        _ => {
            reap(drain.child);
            Ok(())
        }
    })
}

/// The process reading an AppImage's standard error. It lives as long as the program, Oxyde
/// gone or not: a closed pipe would end the program.
struct Drain {
    child: Child,
    kept: File,
}

fn drain(environment: &Environment) -> Option<(Drain, io::PipeWriter)> {
    let kept =
        File::from(rustix::fs::memfd_create("oxyde-program-errors", MemfdFlags::CLOEXEC).ok()?);
    let (reader, writer) = io::pipe().ok()?;
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", DRAIN])
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .current_dir("/")
        .stdin(reader)
        .stdout(kept.try_clone().ok()?)
        .stderr(Stdio::null());
    super::super::linux_open_files::leave_out_of(&mut command);
    // SAFETY: a system call alone between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = command.spawn().ok()?;
    Some((Drain { child, kept }, writer))
}

impl Drain {
    /// Whether the program, now ended, wrote `word`. A process it left may keep the pipe
    /// open: what was read by then is looked at.
    fn said(mut self, word: &str) -> bool {
        for _ in 0..50 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        reap(self.child);
        let mut written = vec![0; 8192];
        let read = self.kept.read_at(&mut written, 0).unwrap_or(0);
        String::from_utf8_lossy(&written[..read])
            .to_lowercase()
            .contains(word)
    }
}

fn reap(mut child: Child) {
    std::thread::spawn(move || child.wait());
}

/// The status of a program that ends at once. It is reaped whenever it ends.
fn watch(mut child: Child) -> Option<ExitStatus> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            let _ = sender.send(status);
        }
    });
    receiver.recv_timeout(AT_ONCE).ok()
}

/// Whether the kernel takes `program`, none of which runs: the terminal's shell would
/// interpret a file that the kernel refuses.
fn accepted(
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
    environment: &Environment,
) -> Result<(), RunError> {
    match spawn(program, arguments, folder, environment, None, true) {
        Ok(child) => {
            end(child);
            Ok(())
        }
        // Tracing is forbidden here: nothing is known.
        Err(error) if error.raw_os_error() == Some(UNTRACED) => Ok(()),
        Err(error) => Err(refused(error, program)),
    }
}

/// Ends a traced child, stopped where it was loaded.
fn end(child: Child) {
    let pid = child.id() as libc::pid_t;
    let mut status = 0;
    // SAFETY: our own child, not waited for yet.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
        loop {
            match libc::waitpid(pid, &mut status, 0) {
                // Its stop can be told before its death.
                found if found == pid && libc::WIFSTOPPED(status) => {}
                -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
                _ => break,
            }
        }
    }
}

/// Why the kernel would not start the program at `path`.
fn refused(error: io::Error, path: &Path) -> RunError {
    match error.raw_os_error() {
        // The file is there: what it names to run it is not.
        Some(libc::ENOENT) if path.exists() => match interpreter(path) {
            Some(name) if name.ends_with('\r') => RunError::WindowsLineEndings,
            Some(name) => RunError::MissingInterpreter(name),
            None => RunError::Other(error.to_string()),
        },
        Some(libc::ENOENT) => RunError::Changed,
        Some(libc::ENOEXEC) => RunError::WrongFormat,
        Some(libc::EACCES | libc::EPERM) => RunError::NotAllowed,
        _ => RunError::Other(error.to_string()),
    }
}

/// The interpreter of a script, or the loader of a binary.
fn interpreter(path: &Path) -> Option<String> {
    let file = detect::open(path)?;
    let mut head = Vec::new();
    (&file).take(4096).read_to_end(&mut head).ok()?;
    if let Some(line) = detect::interpreter_line(&head) {
        return Some(String::from_utf8_lossy(line).into_owned());
    }
    Elf::read(&file, &head)?.interpreter
}

fn in_terminal(
    folder: &Path,
    program: Vec<OsString>,
    closing_prompt: &str,
) -> Result<(), RunError> {
    let environment = environment::of_program();
    accepted(Path::new(&program[0]), &program, folder, &environment)?;
    let mut arguments: Vec<OsString> = ["/bin/sh", "-c", IN_TERMINAL, "sh", closing_prompt]
        .map(OsString::from)
        .into();
    arguments.extend(program);
    match super::super::linux_terminal::run(folder, &arguments, &environment) {
        Ok(true) => Ok(()),
        Ok(false) => Err(RunError::NoTerminal),
        Err(error) => Err(RunError::Other(error)),
    }
}

/// Where `name` is, as a shell finds it: a path from `folder`, or a name in the `PATH` of
/// `environment`, whose relative parts would search the entry's folder.
fn find(name: &OsStr, folder: &Path, environment: &Environment) -> Result<PathBuf, RunError> {
    let runs = |candidate: &PathBuf| candidate.is_file() && detect::may_execute(candidate);
    let found = if name.as_bytes().contains(&b'/') {
        Some(folder.join(name)).filter(runs)
    } else {
        environment
            .iter()
            .find(|(variable, _)| variable == "PATH")
            .and_then(|(_, path)| {
                std::env::split_paths(path)
                    .filter(|part| part.is_absolute())
                    .map(|part| part.join(name))
                    .find(runs)
            })
    };
    found.ok_or_else(|| RunError::MissingProgram(name.to_string_lossy().into_owned()))
}

/// Starts what a desktop entry says, as it was read and shown: once with all of `files`,
/// or once for each as its command takes them.
fn launch(
    launch: &Launch,
    files: &[PathBuf],
    terminal: bool,
    closing_prompt: &str,
) -> Result<(), RunError> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let folder = launch
        .folder
        .as_ref()
        .map_or_else(|| home.clone(), |folder| home.join(folder));
    if !folder.is_dir() {
        return Err(RunError::MissingProgram(folder.display().to_string()));
    }
    let environment = environment::of_program();
    if let Some(name) = &launch.try_exec {
        find(OsStr::new(name), &folder, &environment)?;
    }
    let name = launch.arguments.first().ok_or(RunError::Changed)?;
    let program = find(name, &folder, &environment)?;
    let once = |mut arguments: Vec<OsString>| {
        if terminal {
            arguments[0] = program.clone().into_os_string();
            return in_terminal(&folder, arguments, closing_prompt);
        }
        start(&program, &arguments, &folder, &environment, false)
            .map_err(|error| refused(error, &program))?
    };
    if files.is_empty() {
        return once(launch.arguments.clone());
    }
    // A command that takes no file was not offered any.
    let slot = launch.files.as_ref().ok_or(RunError::Changed)?;
    let files: Vec<OsString> = files.iter().map(|file| file.into()).collect();
    for files in files.chunks(if slot.all { files.len() } else { 1 }) {
        once(launch.with_files(files))?;
    }
    Ok(())
}

/// Shows a script or a desktop entry in an application, which never runs it.
pub(in crate::platform) fn show(path: &str, program: &Program) -> Result<(), RunError> {
    let decoded = crate::utils::path_text::decode(path);
    // A desktop entry's own type would start it in some desktops.
    let content_type = match program.kind {
        ProgramKind::DesktopEntry => PLAIN_TEXT,
        _ => &crate::platform::linux_mime::mime_type(&decoded, false, "").name,
    };
    shown(path, content_type)
}

/// The desktop entry that `item`, a path or a `file` URI, names or links to. `xdg-open`
/// starts such a file on Xfce among others: it is not to get one.
pub(in crate::platform) fn desktop_entry_at(item: &str) -> Option<String> {
    let path = match item.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            PathBuf::from(OsString::from_vec(percent_decode_str(rest).collect()))
        }
        _ if item.starts_with('/') => crate::utils::path_text::decode(item),
        _ => return None,
    };
    let named = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("desktop"))
    };
    let entry = named(&path) || std::fs::canonicalize(&path).is_ok_and(|target| named(&target));
    (entry && path.is_file()).then(|| crate::utils::path_text::encode(&path))
}

/// Shows the desktop entry at `path` as the text it is.
pub(in crate::platform) fn show_entry(path: &str) -> Result<(), RunError> {
    shown(path, PLAIN_TEXT)
}

fn shown(path: &str, content_type: &str) -> Result<(), RunError> {
    match super::super::linux_gio::applications::show(path, content_type) {
        Ok(true) => Ok(()),
        Ok(false) => Err(RunError::NoViewer),
        Err(error) => Err(RunError::Other(error)),
    }
}
