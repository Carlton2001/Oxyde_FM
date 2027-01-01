//! The threads that hold the Windows menus of "More options".
//!
//! A menu stays with the thread that read it until one of its commands runs: the command runs
//! on the same `IContextMenu`, with the IDs it was read with, and its late submenus fill there.
//! One thread serves the menus. It keeps the extensions it loaded, so later menus open
//! sooner, and pumps messages, through which extensions fill "Send to" or carry on a command.
//!
//! - A command may hold its thread with a dialog, or go on through messages: the thread that
//!   runs it serves no further menu, and ends once the command is done, its windows closed
//!   and no Shell handler holds it (`SHSetThreadRef`).
//! - A Shell call cannot be cancelled. A thread busy with one job for `STUCK_AFTER` is left to
//!   it, and the next menu gets a new thread; at most `MAX_THREADS` exist.
//! - A prefetch waits its delay and gives way to every request; of several, only the latest
//!   is read. Once nothing is asked, the session fills its late submenus (`idle`).

use super::super::windows_shell_selection::thread::ShellThread;
use super::menu_session;
use crate::models::CommandError;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_FAILED, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleFlushClipboard, OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentThreadId, SetEvent, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumThreadWindows,
    IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, RegisterClassW, TranslateMessage,
    MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE, WM_DRAWITEM,
    WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WNDCLASSW, WS_POPUP,
};

const STUCK_AFTER: Duration = Duration::from_secs(8);
const MAX_THREADS: usize = 4;
/// How long a thread that ran a command stays at least, for extensions that go on through
/// messages without holding it.
const LINGER: Duration = Duration::from_secs(10);

/// What the session did with a moment where nothing was asked.
pub(super) enum Idle {
    Worked,
    /// Nothing to do, until the given delay at most.
    Wait(Option<Duration>),
}

enum Kind {
    Request,
    Prefetch { due: Instant },
}

struct Job {
    kind: Kind,
    run: Box<dyn FnOnce() + Send>,
}

struct Worker {
    jobs: Mutex<VecDeque<Job>>,
    wake: Event,
    /// Serves no further menu: ends once it has nothing left to do.
    retired: AtomicBool,
    alive: AtomicBool,
    /// When the current job started (`now_ms`), 0 while waiting.
    busy_since: AtomicU64,
}

/// An auto-reset event, set for every job.
struct Event(HANDLE);

// SAFETY: an event handle may be set, waited on and closed from any thread.
unsafe impl Send for Event {}
// SAFETY: as above; setting and waiting need no exclusive access.
unsafe impl Sync for Event {}

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

static CURRENT: Mutex<Option<Arc<Worker>>> = Mutex::new(None);
static THREADS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static OWN: RefCell<Option<Arc<Worker>>> = const { RefCell::new(None) };
    static OWNER: Cell<HWND> = Cell::new(HWND::default());
}

/// Milliseconds since the first call, from 1.
fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

impl Worker {
    fn push(&self, job: Job) {
        lock(&self.jobs).push_back(job);
        self.wake();
    }

    fn wake(&self) {
        // A failure leaves the job until the next message or job wakes the thread.
        let _ = unsafe { SetEvent(self.wake.0) };
    }

    /// Whether the current job has run `STUCK_AFTER` at `now` (`now_ms`).
    fn stuck_at(&self, now: u64) -> bool {
        let since = self.busy_since.load(Ordering::Acquire);
        since != 0 && now.saturating_sub(since) >= STUCK_AFTER.as_millis() as u64
    }

    /// The job to run now, or how long until the waiting prefetch is due.
    fn take(&self) -> Result<Job, Option<Duration>> {
        let mut jobs = lock(&self.jobs);
        if let Some(at) = jobs
            .iter()
            .position(|job| matches!(job.kind, Kind::Request))
        {
            return Ok(jobs.remove(at).expect("position is in the queue"));
        }
        // Only prefetches are left: the latest is the only one worth reading.
        while jobs.len() > 1 {
            jobs.pop_front();
        }
        let Some(Kind::Prefetch { due }) = jobs.front().map(|job| &job.kind) else {
            return Err(None);
        };
        let now = Instant::now();
        if *due <= now {
            Ok(jobs.pop_front().expect("a prefetch is in the queue"))
        } else {
            Err(Some(*due - now))
        }
    }

    fn has_due_job(&self) -> bool {
        let now = Instant::now();
        lock(&self.jobs).iter().any(|job| match job.kind {
            Kind::Request => true,
            Kind::Prefetch { due } => due <= now,
        })
    }

    /// Runs `run` as the current job, for `stuck`.
    fn busy<T>(&self, run: impl FnOnce() -> T) -> T {
        self.busy_since.store(now_ms(), Ordering::Release);
        let result = run();
        self.busy_since.store(0, Ordering::Release);
        result
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn unavailable(detail: &str) -> CommandError {
    CommandError::SystemError(format!("Windows menu thread {detail}"))
}

fn new_worker() -> windows::core::Result<Worker> {
    let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
    Ok(Worker {
        jobs: Mutex::new(VecDeque::new()),
        wake: Event(event),
        retired: AtomicBool::new(false),
        alive: AtomicBool::new(true),
        busy_since: AtomicU64::new(0),
    })
}

fn spawn() -> Result<Arc<Worker>, CommandError> {
    let started = THREADS.try_update(Ordering::AcqRel, Ordering::Acquire, |threads| {
        (threads < MAX_THREADS).then_some(threads + 1)
    });
    if started.is_err() {
        return Err(unavailable(
            "limit reached: Shell extensions are still busy",
        ));
    }
    let spawned = new_worker()
        .map(Arc::new)
        .map_err(|error| error.to_string())
        .and_then(|worker| {
            let running = worker.clone();
            std::thread::Builder::new()
                .name("oxyde-shell-menu".into())
                .spawn(move || run(running))
                .map(|_| worker)
                .map_err(|error| error.to_string())
        });
    spawned.map_err(|error| {
        THREADS.fetch_sub(1, Ordering::AcqRel);
        unavailable(&format!("cannot start: {error}"))
    })
}

/// The thread serving menus, started if needed.
fn current() -> Result<Arc<Worker>, CommandError> {
    let mut slot = lock(&CURRENT);
    if let Some(worker) = slot
        .as_ref()
        .filter(|worker| worker.alive.load(Ordering::Acquire))
    {
        return Ok(worker.clone());
    }
    let worker = spawn()?;
    *slot = Some(worker.clone());
    Ok(worker)
}

/// Leaves `worker` to the Shell call holding it: its waiting jobs go, and it serves no
/// further menu.
fn abandon(worker: &Arc<Worker>) {
    {
        let mut slot = lock(&CURRENT);
        if slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, worker))
        {
            *slot = None;
        }
    }
    worker.retired.store(true, Ordering::Release);
    lock(&worker.jobs).clear();
    worker.wake();
    log::warn!("A Shell extension holds the Windows menu thread; the next menu uses another");
}

fn send<T: Send + 'static>(
    worker: &Worker,
    job: impl FnOnce() -> T + Send + 'static,
) -> mpsc::Receiver<T> {
    let (sender, receiver) = mpsc::sync_channel(1);
    worker.push(Job {
        kind: Kind::Request,
        run: Box::new(move || {
            let _ = sender.send(job());
        }),
    });
    receiver
}

/// Runs `job` on the thread serving menus and waits for it.
pub(super) fn call<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    let worker = current()?;
    let answer = send(&worker, job);
    loop {
        match answer.recv_timeout(Duration::from_millis(200)) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(unavailable("ended")),
            Err(mpsc::RecvTimeoutError::Timeout) if !worker.alive.load(Ordering::Acquire) => {
                return Err(unavailable("ended"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) if worker.stuck_at(now_ms()) => {
                abandon(&worker);
                return Err(unavailable("does not answer: a Shell extension holds it"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Runs `job`, a command, on the thread holding the current menu, which then serves no
/// further menu. Waits as long as the command holds the thread, but not for an extension
/// that keeps it from starting.
pub(super) fn call_retiring<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    let held = lock(&CURRENT)
        .take()
        .filter(|worker| worker.alive.load(Ordering::Acquire));
    let worker = match held {
        Some(worker) => worker,
        None => spawn()?,
    };
    worker.retired.store(true, Ordering::Release);
    run_alone(&worker, job, now_ms)
}

fn run_alone<T: Send + 'static>(
    worker: &Arc<Worker>,
    job: impl FnOnce() -> T + Send + 'static,
    now: impl Fn() -> u64,
) -> Result<T, CommandError> {
    let started = Arc::new(AtomicBool::new(false));
    let running = started.clone();
    let answer = send(worker, move || {
        running.store(true, Ordering::Release);
        job()
    });
    let mut left = false;
    loop {
        match answer.recv_timeout(Duration::from_millis(200)) {
            Ok(value) => return Ok(value),
            // Dropped from the queue, it can no longer run.
            Err(mpsc::RecvTimeoutError::Disconnected) if left => {
                return Err(unavailable("does not answer: a Shell extension holds it"));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(unavailable("ended")),
            // Taken from the queue just before, it runs all the same and is awaited.
            Err(mpsc::RecvTimeoutError::Timeout)
                if !left && !started.load(Ordering::Acquire) && worker.stuck_at(now()) =>
            {
                abandon(worker);
                left = true;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Queues `job` to run after `delay`, unless a later prefetch replaces it first.
pub(super) fn prefetch(job: impl FnOnce() + Send + 'static, delay: Duration) {
    if let Ok(worker) = current() {
        worker.push(Job {
            kind: Kind::Prefetch {
                due: Instant::now() + delay,
            },
            run: Box::new(job),
        });
    }
}

/// Queues `job` on the thread serving menus, if one runs, without waiting; prefetches not
/// started yet are dropped.
pub(super) fn post_dropping_prefetches(job: impl FnOnce() + Send + 'static) {
    let worker = lock(&CURRENT)
        .clone()
        .filter(|worker| worker.alive.load(Ordering::Acquire));
    if let Some(worker) = worker {
        lock(&worker.jobs).retain(|job| matches!(job.kind, Kind::Request));
        worker.push(Job {
            kind: Kind::Request,
            run: Box::new(job),
        });
    }
}

/// On a menu thread: whether a job waits, which a long fill gives way to.
pub(super) fn job_waiting() -> bool {
    OWN.with(|own| own.borrow().as_ref().is_some_and(|own| own.has_due_job()))
}

/// On a menu thread: its hidden window, which owns the menus and gets their messages.
pub(super) fn owner_window() -> HWND {
    OWNER.with(Cell::get)
}

/// On a menu thread: handles the messages of `duration`.
pub(super) fn pump_for(duration: Duration) {
    unsafe {
        MsgWaitForMultipleObjectsEx(
            None,
            duration.as_millis() as u32,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    pump_messages();
}

fn pump_messages() {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Sleeps until a job is pushed, a message comes or `timeout` passes.
fn wait(worker: &Worker, timeout: Option<Duration>) {
    let milliseconds = timeout.map_or(INFINITE, |timeout| timeout.as_millis() as u32);
    let waited = unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&[worker.wake.0]),
            milliseconds,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    // A failing wait returns at once: look again a little later rather than spin.
    if waited == WAIT_FAILED {
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Ends the thread's account however it stops, panics included.
struct Exit(Arc<Worker>);

impl Drop for Exit {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::Release);
        lock(&self.0.jobs).clear();
        THREADS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Ole;

impl Drop for Ole {
    fn drop(&mut self) {
        unsafe {
            // Clipboard data an extension set stays available once the thread is gone.
            let _ = OleFlushClipboard();
            OleUninitialize();
        }
    }
}

fn run(worker: Arc<Worker>) {
    let _exit = Exit(worker.clone());
    // OLE rather than COM alone: extensions may use the OLE clipboard and drag and drop.
    if unsafe { OleInitialize(None) }.is_err() {
        return;
    }
    let _ole = Ole;
    let shell_thread = ShellThread::new().ok();
    let window = create_owner_window();
    OWNER.with(|owner| owner.set(window.unwrap_or_default()));
    OWN.with(|own| *own.borrow_mut() = Some(worker.clone()));
    let mut retired_at = None;
    loop {
        pump_messages();
        let due = match worker.take() {
            Ok(job) => {
                worker.busy(job.run);
                continue;
            }
            Err(due) => due,
        };
        if worker.retired.load(Ordering::Acquire) {
            let since = *retired_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= LINGER
                && !shell_thread.as_ref().is_some_and(ShellThread::held)
                && !shows_windows()
            {
                break;
            }
            wait(&worker, Some(Duration::from_millis(250)));
            continue;
        }
        match worker.busy(menu_session::idle) {
            Idle::Worked => {}
            Idle::Wait(idle) => wait(&worker, [due, idle].into_iter().flatten().min()),
        }
    }
    menu_session::release();
    OWN.with(|own| own.borrow_mut().take());
    if let Some(window) = window {
        let _ = unsafe { DestroyWindow(window) };
    }
}

/// Whether a window of this thread shows, such as a command's dialog.
fn shows_windows() -> bool {
    unsafe extern "system" fn visible(window: HWND, found: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(window) }.as_bool() {
            unsafe { *(found.0 as *mut bool) = true };
            return false.into();
        }
        true.into()
    }
    let mut found = false;
    let _ = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visible),
            LPARAM(&mut found as *mut bool as isize),
        )
    };
    found
}

extern "system" fn owner_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        message,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        if let Some(result) = menu_session::forward(message, wparam, lparam) {
            return result;
        }
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// A hidden window that owns the menus, so that the messages extensions send while they
/// build them reach this thread.
fn create_owner_window() -> Option<HWND> {
    let class = w!("OxydeShellMenuOwner");
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let description = WNDCLASSW {
        lpfnWndProc: Some(owner_proc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    // A later thread finds the class registered: ERROR_CLASS_ALREADY_EXISTS.
    let _ = unsafe { RegisterClassW(&description) };
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .ok()
}

#[cfg(test)]
#[path = "tests/menu_thread.rs"]
mod tests;
