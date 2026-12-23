//! Tells the user why Oxyde shows no window: a desktop notification, since the terminal is
//! rarely seen and drawing a message needs what just failed.
use std::collections::HashMap;
use zbus::zvariant::Value;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
/// Stays until the user closes it.
const CRITICAL: u8 = 2;

pub(super) fn show(title: &str, message: &str) {
    eprintln!("{message}");
    if let Err(error) = notify(title, message) {
        log::warn!("Cannot show the startup error as a notification: {error}");
    }
}

fn notify(title: &str, message: &str) -> zbus::Result<()> {
    let connection = zbus::blocking::connection::Builder::session()?
        .method_timeout(std::time::Duration::from_secs(5))
        .build()?;
    // No `desktop-entry` hint: GNOME drops an application's notifications as it ends.
    let hints = HashMap::from([("urgency", Value::U8(CRITICAL))]);
    connection.call_method(
        Some(NOTIFICATIONS),
        "/org/freedesktop/Notifications",
        Some(NOTIFICATIONS),
        "Notify",
        &(
            "Oxyde",
            0u32,
            "io.github.Carlton2001.Oxyde",
            title,
            escaped(message),
            Vec::<&str>::new(),
            hints,
            -1i32,
        ),
    )?;
    Ok(())
}

/// The body may hold markup, which a path or an error must not start.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
#[path = "linux_startup_error/tests/escaping.rs"]
mod tests;
