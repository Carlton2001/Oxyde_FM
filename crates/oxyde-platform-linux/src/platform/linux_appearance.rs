//! The light or dark preference desktops publish through the settings portal.
use zbus::zvariant::Value;

/// A portal the session has not started yet may take seconds: past this, GPUI's own
/// listener reports the preference.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// What the portal answers for `color-scheme`, `None` without a portal that knows it.
pub(super) fn prefers_dark() -> Option<bool> {
    let read = || -> zbus::Result<Option<bool>> {
        let connection = zbus::blocking::connection::Builder::session()?
            .method_timeout(TIMEOUT)
            .build()?;
        let reply = connection.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "Read",
            &("org.freedesktop.appearance", "color-scheme"),
        )?;
        let body = reply.body();
        Ok(dark(&body.deserialize::<Value>()?))
    };
    read().unwrap_or_else(|error| {
        log::info!("The desktop does not tell its light or dark mode: {error}");
        None
    })
}

/// 1 asks for dark, 2 for light. 0 states no preference: desktops with a dark mode send it
/// for their ordinary light one, as GNOME does. `Read` wraps its value in two variants.
fn dark(value: &Value) -> Option<bool> {
    match value {
        Value::Value(inner) => dark(inner),
        Value::U32(scheme) => Some(*scheme == 1),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
