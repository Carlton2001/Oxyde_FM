//! UDisks2 announces plugged and removed devices, which the mount table does not show
//! while they stay unmounted, and the mount points it records after the kernel's; GVfs
//! announces the network shares it mounts, and the phones and cameras plugged in.
use super::devices::MONITOR;
use super::udisks::SERVICE;
use crate::utils::change_signal::ChangeSignal;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::OwnedValue;
use zbus::MatchRule;

/// A blocking signal iterator cannot be woken: dropping the guard ends the thread at the
/// next signal.
pub(super) struct Signals {
    stopped: Arc<AtomicBool>,
}

impl Drop for Signals {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

pub(super) fn start(revision: Arc<ChangeSignal>) -> zbus::Result<Signals> {
    // A connection of its own, so that waiting never holds the one blocking calls share.
    let connection = Connection::system()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)?
        .path_namespace("/org/freedesktop/UDisks2")?
        .build();
    listen(connection, rule, revision, "oxyde-udisks-signals", relevant)
}

/// GVfs mounts network shares and phones inside its single FUSE mount, which the mount
/// table does not see change: its mount tracker announces them, for Oxyde as for Nautilus,
/// and its volume monitors the phones to mount. Both speak from under one path.
pub(super) fn gvfs(revision: Arc<ChangeSignal>) -> zbus::Result<Signals> {
    let connection = Connection::session()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .path_namespace("/org/gtk")?
        .build();
    listen(
        connection,
        rule,
        revision,
        "oxyde-gvfs-signals",
        announces_mounts,
    )
}

fn announces_mounts(message: &zbus::Message) -> bool {
    let header = message.header();
    let member = header.member().map(|member| member.as_str());
    match header.interface().map(|interface| interface.as_str()) {
        Some("org.gtk.vfs.MountTracker") => true,
        // `VolumeAdded`, `VolumeChanged` and `VolumeRemoved`; its mounts are the tracker's.
        Some(MONITOR) => member.is_some_and(|member| member.starts_with("Volume")),
        _ => false,
    }
}

fn listen(
    connection: Connection,
    rule: MatchRule<'static>,
    revision: Arc<ChangeSignal>,
    name: &str,
    relevant: fn(&zbus::Message) -> bool,
) -> zbus::Result<Signals> {
    let signals = MessageIterator::for_match_rule(rule, &connection, None)?;
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = stopped.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _connection = connection;
            for message in signals.flatten() {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                if relevant(&message) {
                    revision.notify();
                }
            }
        })
        .map_err(|error| zbus::Error::InputOutput(Arc::new(error)))?;
    Ok(Signals { stopped })
}

/// Devices added or removed, and filesystem or block changes such as mount points and
/// labels; job progress and drive health readings are ignored.
fn relevant(message: &zbus::Message) -> bool {
    let header = message.header();
    match header.member().map(|member| member.as_str()) {
        Some("InterfacesAdded" | "InterfacesRemoved") => true,
        Some("PropertiesChanged") => message
            .body()
            .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
            .is_ok_and(|(interface, _, _)| {
                matches!(
                    interface.as_str(),
                    "org.freedesktop.UDisks2.Filesystem" | "org.freedesktop.UDisks2.Block"
                )
            }),
        _ => false,
    }
}
