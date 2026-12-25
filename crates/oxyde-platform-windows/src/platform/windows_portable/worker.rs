//! The devices the interface browses, open on a thread of their own: a device answers one
//! request at a time, and reads faster while it stays open.
use super::super::windows_com::ComApartment;
use super::events::Watch;
use super::session::{cancelled, Access, Item, Session};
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
    loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(items) => return items,
            // Given up: the device is not waited for.
            Err(_) if cancel.load(Ordering::Acquire) => return Err(cancelled()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other("No answer from the device"))
            }
        }
    }
}

/// Whether `device` shares a storage, which a phone does not while it only charges, nor
/// always while it is locked. None without an answer within `timeout`, as during a long
/// transfer. One that shares nothing stays open, and tells when it does.
pub(super) fn shares_files(device: String, timeout: Duration) -> Option<bool> {
    let (reply, answer) = channel();
    submit(Box::new(move |devices| {
        let shares = match list_open(devices, &device, &[], &AtomicBool::new(false)) {
            Ok(storages) => !storages.is_empty(),
            Err(error) => {
                log::debug!("Portable device not read: {error}");
                false
            }
        };
        if let Some(open) = devices.get_mut(&device) {
            if shares {
                open.watch = None;
            } else if open.watch.is_none() {
                open.watch = Watch::start(&open.session.device);
            }
        }
        let _ = reply.send(shares);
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
    let mut session = Session::open(device, Access::Read)?;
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
