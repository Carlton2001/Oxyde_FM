//! GNOME Disks' format dialog, which Nautilus opens from a volume's menu. Disks asks for
//! confirmation, unmounts the volume and formats it through UDisks2.
use super::VolumeError;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, Value};

/// Disks' D-Bus name and object path, which Nautilus calls.
const DISKS: &str = "org.gnome.DiskUtility";
const DISKS_PATH: &str = "/org/gnome/DiskUtility";

static AVAILABLE: AtomicBool = AtomicBool::new(false);
static PROBE: Once = Once::new();

/// Whether the session bus can start Disks, as Nautilus checks once at its start; a
/// Flatpak of Disks exports its name too. Blocks on the bus the first time only.
pub(super) fn probe() {
    PROBE.call_once(|| {
        let names = Connection::session().and_then(|connection| {
            Ok(zbus::blocking::fdo::DBusProxy::new(&connection)?.list_activatable_names()?)
        });
        match names {
            Ok(names) => AVAILABLE.store(
                names.iter().any(|name| name.as_str() == DISKS),
                Ordering::Relaxed,
            ),
            Err(error) => log::warn!("Listing the session bus's services failed: {error}"),
        }
    });
}

/// Whether the probe found Disks: false until it has run.
pub(super) fn available() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

/// Asks Disks to open its format dialog on `device`, as `gnome-disks --block-device
/// <device> --format-device`, through `org.gtk.Application.CommandLine` as Nautilus does.
/// Returns once Disks has taken the request, not when the dialog closes.
pub(super) fn open(device: &str) -> Result<(), VolumeError> {
    let options = HashMap::from([
        ("block-device", Value::from(device)),
        ("format-device", Value::from(true)),
    ]);
    let platform_data = HashMap::from([("options", Value::from(options))]);
    let failed = |error: zbus::Error| VolumeError::Other(error.to_string());
    let connection = Connection::session().map_err(failed)?;
    connection
        .call_method(
            Some(DISKS),
            DISKS_PATH,
            Some("org.gtk.Application"),
            "CommandLine",
            &(
                ObjectPath::from_static_str_unchecked(DISKS_PATH),
                Vec::<Vec<u8>>::new(),
                platform_data,
            ),
        )
        .map_err(failed)?;
    Ok(())
}
