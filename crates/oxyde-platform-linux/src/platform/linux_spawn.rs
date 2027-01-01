//! Starts a worker without copying Oxyde's memory map.
//!
//! The standard library forks as soon as something must run between fork and exec. A fork
//! marks every page of Oxyde as shared, so that each thread, the one that draws included,
//! takes a fault on each page it writes to afterwards: with some hundred thumbnails a second,
//! a frame took twice as long. Here the new process borrows Oxyde's memory until its exec, as
//! with `posix_spawn`, which has no step for the confinement and the limits of a worker.
use rustix::process::Pid;
use std::ffi::{c_char, c_int, c_void, CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::process::{ChildStdin, ChildStdout};

/// What the new process does before its program, in Oxyde's memory: system calls alone,
/// nothing that allocates, locks or panics.
pub(super) type Step = Box<dyn FnMut() -> io::Result<()> + Send + Sync>;

/// Enough for the steps and for `execvpe`, which writes the paths it tries there.
const STACK_BYTES: usize = 256 * 1024;
/// The highest signal number.
const SIGNALS: c_int = 64;

/// A program to start, with its arguments and the variables it sees, no other.
pub(super) struct Command {
    program: OsString,
    arguments: Vec<OsString>,
    environment: Vec<(OsString, OsString)>,
}

impl Command {
    pub(super) fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            arguments: Vec::new(),
            environment: Vec::new(),
        }
    }

    pub(super) fn arg(&mut self, argument: impl Into<OsString>) -> &mut Self {
        self.arguments.push(argument.into());
        self
    }

    pub(super) fn args<T: Into<OsString>>(
        &mut self,
        arguments: impl IntoIterator<Item = T>,
    ) -> &mut Self {
        self.arguments.extend(arguments.into_iter().map(Into::into));
        self
    }

    pub(super) fn env(
        &mut self,
        name: impl Into<OsString>,
        value: impl Into<OsString>,
    ) -> &mut Self {
        self.environment.push((name.into(), value.into()));
        self
    }

    pub(super) fn envs<N: Into<OsString>>(
        &mut self,
        variables: impl IntoIterator<Item = (N, OsString)>,
    ) -> &mut Self {
        for (name, value) in variables {
            self.env(name, value);
        }
        self
    }

    /// The same for the standard library.
    pub(super) fn to_std(&self) -> std::process::Command {
        let mut command = std::process::Command::new(&self.program);
        command
            .args(&self.arguments)
            .env_clear()
            .envs(self.environment.iter().map(|(name, value)| (name, value)));
        command
    }
}

/// A process that its owner must reap.
pub(super) struct Started {
    pub(super) pid: Pid,
    pub(super) input: ChildStdin,
    pub(super) output: ChildStdout,
}

/// All that the new process uses, made before it exists.
struct Plan<'a> {
    program: *const c_char,
    arguments: *const *const c_char,
    environment: *const *const c_char,
    streams: [RawFd; 3],
    steps: &'a mut [Step],
    /// Why the program did not start, as the new process writes it.
    error: c_int,
}

/// Starts `command`, whose errors are not read, after `steps`, run in their order.
pub(super) fn start(command: &Command, steps: &mut [Step]) -> io::Result<Started> {
    let program = text(&command.program)?;
    let arguments = command.arguments.iter().map(|argument| text(argument));
    let arguments: Vec<_> = arguments.collect::<io::Result<_>>()?;
    let environment = command.environment.iter().map(|(name, value)| {
        let parts = [name.as_bytes(), b"=", value.as_bytes()];
        Ok(CString::new(parts.concat())?)
    });
    let environment: Vec<_> = environment.collect::<io::Result<_>>()?;
    let arguments = pointers(std::iter::once(&program).chain(&arguments));
    let environment = pointers(&environment);
    let (their_input, input) = io::pipe()?;
    let (output, their_output) = io::pipe()?;
    let nowhere = std::fs::OpenOptions::new().write(true).open("/dev/null")?;
    let pid = launch(&mut Plan {
        program: program.as_ptr(),
        arguments: arguments.as_ptr(),
        environment: environment.as_ptr(),
        streams: [
            their_input.as_raw_fd(),
            their_output.as_raw_fd(),
            nowhere.as_raw_fd(),
        ],
        steps,
        error: 0,
    })?;
    Ok(Started {
        pid,
        input: OwnedFd::from(input).into(),
        output: OwnedFd::from(output).into(),
    })
}

fn text(value: &OsStr) -> io::Result<CString> {
    Ok(CString::new(value.as_bytes())?)
}

/// The list C expects, which ends with a null pointer.
fn pointers<'a>(texts: impl IntoIterator<Item = &'a CString>) -> Vec<*const c_char> {
    let texts = texts.into_iter().map(|text| text.as_ptr());
    texts.chain([std::ptr::null()]).collect()
}

fn launch(plan: &mut Plan) -> io::Result<Pid> {
    let mut stack = Vec::<u128>::with_capacity(STACK_BYTES / size_of::<u128>());
    let plan: *mut Plan = plan;
    // SAFETY: this thread waits until the new process has started its program or ended, so
    // that the stack, the plan and what it points to outlive its use of them, and no one else
    // uses them meanwhile. With every signal blocked, no handler of Oxyde runs there.
    let started = unsafe {
        let mut every = std::mem::zeroed();
        let mut before = std::mem::zeroed();
        libc::sigfillset(&mut every);
        libc::pthread_sigmask(libc::SIG_SETMASK, &every, &mut before);
        let pid = libc::clone(
            enter,
            stack.as_mut_ptr().add(stack.capacity()).cast(),
            libc::CLONE_VM | libc::CLONE_VFORK | libc::SIGCHLD,
            plan.cast(),
        );
        let started = if pid < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(pid)
        };
        libc::pthread_sigmask(libc::SIG_SETMASK, &before, std::ptr::null_mut());
        started
    };
    let pid = Pid::from_raw(started?).ok_or_else(|| io::Error::other("No worker process"))?;
    // SAFETY: the new process no longer uses the plan.
    match unsafe { std::ptr::read_volatile(&raw const (*plan).error) } {
        0 => Ok(pid),
        error => {
            let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty());
            Err(io::Error::from_raw_os_error(error))
        }
    }
}

/// The new process, until it starts its program.
extern "C" fn enter(plan: *mut c_void) -> c_int {
    let plan = plan.cast::<Plan>();
    // SAFETY: `launch` lends the plan to this process alone.
    unsafe {
        let error = match prepare(&mut *plan) {
            Ok(()) => {
                libc::execvpe((*plan).program, (*plan).arguments, (*plan).environment);
                io::Error::last_os_error()
            }
            Err(error) => error,
        };
        let error = error.raw_os_error().unwrap_or(libc::EINVAL);
        std::ptr::write_volatile(&raw mut (*plan).error, error);
        // Without Oxyde's own exit functions, which would run in its memory.
        libc::_exit(127)
    }
}

fn prepare(plan: &mut Plan) -> io::Result<()> {
    for (place, &stream) in (0..).zip(&plan.streams) {
        // SAFETY: a system call, on a descriptor that `start` keeps open.
        if unsafe { libc::dup2(stream, place) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    close_others_at_exec();
    restore_signals()?;
    plan.steps.iter_mut().try_for_each(|step| step())
}

/// Oxyde opens all it has closed at exec, but a library may not. What a step then leaves open
/// stays so. Older kernels than 5.11 refuse, and only lose this precaution.
fn close_others_at_exec() {
    // SAFETY: a system call on the descriptors of the new process, which has its own table.
    unsafe {
        libc::syscall(
            libc::SYS_close_range,
            libc::STDERR_FILENO as libc::c_uint + 1,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        );
    }
}

/// Every signal unblocked, after the handlers of Oxyde have been taken away. An exec leaves
/// ignored signals ignored, and Rust ignores the one of closed pipes.
fn restore_signals() -> io::Result<()> {
    // SAFETY: system calls on local values. The new process has its own handlers.
    unsafe {
        for signal in 1..=SIGNALS {
            let mut action: libc::sigaction = std::mem::zeroed();
            // Refused for the signals the C library keeps.
            if libc::sigaction(signal, std::ptr::null(), &mut action) != 0 {
                continue;
            }
            let handled = ![libc::SIG_DFL, libc::SIG_IGN].contains(&action.sa_sigaction);
            if handled || signal == libc::SIGPIPE {
                let default: libc::sigaction = std::mem::zeroed();
                libc::sigaction(signal, &default, std::ptr::null_mut());
            }
        }
        let mut none = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        if libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "linux_spawn/tests/spawn.rs"]
mod tests;
