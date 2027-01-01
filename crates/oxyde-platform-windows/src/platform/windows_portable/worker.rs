//! The devices the interface browses, open on a thread of their own: a device answers one
//! request at a time, and reads faster while it stays open.
use super::super::windows_com::ComApartment;
use super::events::Watch;
use super::session::{cancelled, Item, Session};
use super::{made_by_apple, Storage};
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Job = Box<dyn FnOnce(&mut Devices) + Send>;

/// The open devices, by their Plug and Play identifier.
type Devices = HashMap<String, Open>;

struct Open {
    // Before the session it listens to.
    watch: Option<Watch>,
    session: Session,
}

static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);
/// How long a device stays open after the last request.
const IDLE: Duration = Duration::from_secs(30);

/// Lists the folder `names` lead to from the root of `device`.
pub(super) fn list(
    device: String,
    names: Vec<String>,
    cancel: Arc<AtomicBool>,
) -> io::Result<Vec<Item>> {
    let (reply, answer) = channel();
    let wanted = cancel.clone();
    submit(Box::new(move |devices| {
        // Superseded while the device answered another request.
        if wanted.load(Ordering::Acquire) {
            return;
        }
        let _ = reply.send(list_open(devices, &device, &names, &wanted));
    }))?;
    wait(answer, &cancel)
}

fn wait<T>(answer: Receiver<io::Result<T>>, cancel: &AtomicBool) -> io::Result<T> {
    loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return answer,
            // Given up: the device is not waited for.
            Err(_) if cancel.load(Ordering::Acquire) => return Err(cancelled()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other("No answer from the device"))
            }
        }
    }
}

/// Asks `device` about a file of a folder listed before: the session, which knows its
/// objects, is kept as long as the device answers.
pub(super) fn ask<T: Send + 'static>(
    device: String,
    cancel: Arc<AtomicBool>,
    request: impl FnOnce(&mut Session) -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let (reply, answer) = channel();
    let wanted = cancel.clone();
    submit(Box::new(move |devices| {
        if wanted.load(Ordering::Acquire) {
            return;
        }
        let answer = opened(devices, &device).and_then(|open| request(&mut open.session));
        let gone = |error: &io::Error| error.kind() == io::ErrorKind::NotConnected;
        if answer.as_ref().err().is_some_and(gone) {
            drop(devices.remove(&device));
        }
        let _ = reply.send(answer);
    }))?;
    wait(answer, &cancel)
}

fn opened<'a>(devices: &'a mut Devices, device: &str) -> io::Result<&'a mut Open> {
    if !devices.contains_key(device) {
        let (session, _) = Session::open_fully(device)?;
        let watch = None;
        devices.insert(device.to_owned(), Open { watch, session });
    }
    devices.get_mut(device).ok_or_else(super::session::missing)
}

/// The storages `device` shares: none while a phone only charges, nor always while it is
/// locked. None without an answer within `timeout`, as during a long transfer. One that
/// shares nothing stays open, and tells when it does. An answer that comes too late is kept
/// for the next list, as one to a question asked at `change`.
pub(super) fn storages(device: String, change: u64, timeout: Duration) -> Option<Vec<Storage>> {
    let (reply, answer) = channel();
    submit(Box::new(move |devices| {
        let mut items =
            list_open(devices, &device, &[], &AtomicBool::new(false)).unwrap_or_else(|error| {
                log::debug!("Portable device not read: {error}");
                Vec::new()
            });
        let mut storages = Vec::new();
        if let Some(open) = devices.get_mut(&device) {
            if made_by_apple(&device) {
                items.retain(|storage| !open.session.is_empty(&storage.id));
            }
            if items.is_empty() {
                if open.watch.is_none() {
                    open.watch = Watch::start(&open.session.device);
                }
            } else {
                open.watch = None;
            }
            storages.extend(items.into_iter().map(|item| Storage {
                takes: open.session.takes(&item),
                name: item.name,
            }));
        }
        if let Err(late) = reply.send(storages) {
            super::learn_late(&device, change, late.0);
        }
    }))
    .ok()?;
    answer.recv_timeout(timeout).ok()
}

/// Closes the devices `gone` tells, if any is open.
pub(super) fn close(gone: impl Fn(&str) -> bool + Send + 'static) {
    let jobs = JOBS.lock().unwrap_or_else(|lock| lock.into_inner());
    if let Some(jobs) = jobs.as_ref() {
        let _ = jobs.send(Box::new(move |devices| devices.retain(|id, _| !gone(id))));
    }
}

fn submit(job: Job) -> io::Result<()> {
    let mut jobs = JOBS.lock().unwrap_or_else(|lock| lock.into_inner());
    let job = match jobs.as_ref() {
        Some(sender) => match sender.send(job) {
            Ok(()) => return Ok(()),
            Err(refused) => refused.0,
        },
        None => job,
    };
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .name("oxyde-portable".into())
        .spawn(move || serve(receiver))?;
    let _ = sender.send(job);
    *jobs = Some(sender);
    Ok(())
}

fn serve(jobs: Receiver<Job>) {
    let _com = match ComApartment::mta_or_existing() {
        Ok(com) => com,
        Err(error) => {
            log::warn!("No COM for portable devices: {error}");
            return;
        }
    };
    let mut devices = Devices::new();
    loop {
        let job = if devices.values().all(|open| open.watch.is_some()) {
            jobs.recv().ok()
        } else {
            match jobs.recv_timeout(IDLE) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => {
                    devices.retain(|_, open| open.watch.is_some());
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => None,
            }
        };
        let Some(job) = job else { return };
        job(&mut devices);
    }
}

fn list_open(
    devices: &mut Devices,
    device: &str,
    names: &[String],
    cancel: &AtomicBool,
) -> io::Result<Vec<Item>> {
    if let Some(open) = devices.get_mut(device) {
        match open.session.list(names, cancel) {
            Ok(items) => return Ok(items),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
            // Unplugged since, or a folder removed or made on the device: opened afresh.
            Err(_) => drop(devices.remove(device)),
        }
    }
    let (mut session, _) = Session::open_fully(device)?;
    let items = session.list(names, cancel);
    // A folder that is not there says nothing against the device.
    let answers = items.as_ref().err().is_none_or(|error| {
        matches!(
            error.kind(),
            io::ErrorKind::Interrupted | io::ErrorKind::NotFound
        )
    });
    if answers {
        let watch = None;
        devices.insert(device.to_owned(), Open { watch, session });
    }
    items
}
