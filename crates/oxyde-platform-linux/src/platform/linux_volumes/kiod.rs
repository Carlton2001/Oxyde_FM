//! KDE's daemon for phones, `kiod`. It opens a phone for Dolphin and keeps it, even once
//! Dolphin is closed, while MTP serves one program at a time.
use std::collections::BTreeSet;
use std::path::Path;
use zbus::blocking::Connection;

/// Holds the files that Dolphin gave to programs which only take local ones, to send back
/// what they change: the daemon is not disturbed then.
const WATCHES_FILES: &str = "kioexecd";

/// The daemon among the `holders` of a phone: `kiod6`, or `kiod5` under Plasma 5.
pub(super) fn among(holders: &[String]) -> Option<&String> {
    holders.iter().find(|name| {
        name.strip_prefix("kiod")
            .is_some_and(|version| version.parse::<u8>().is_ok())
    })
}

/// The programs that browse a phone or copy its files through KDE. Each has a worker of
/// its own, which goes with it.
pub(super) fn users() -> Vec<String> {
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let users: BTreeSet<String> = processes
        .flatten()
        .filter_map(|process| std::fs::read(process.path().join("cmdline")).ok())
        .filter_map(|command| user(&command))
        .collect();
    users.into_iter().collect()
}

/// The program served by a worker: `Dolphin` for `kioworker …/kf6/kio/mtp.so mtp "" \
/// local:/run/user/1000/dolphinFWlIDO.2.kioworker.socket`, whose name ends with six
/// random characters.
fn user(command: &[u8]) -> Option<String> {
    let arguments: Vec<_> = command
        .split(|&byte| byte == 0)
        .map(String::from_utf8_lossy)
        .collect();
    arguments
        .iter()
        .find(|argument| argument.ends_with("/mtp.so"))?;
    let program = arguments.iter().find_map(|argument| {
        let socket = Path::new(argument.strip_prefix("local:")?).file_name()?;
        let name = socket.to_str()?.split('.').next()?;
        let mut letters = name.get(..name.len().checked_sub(6)?)?.chars();
        Some(letters.next()?.to_uppercase().chain(letters).collect())
    });
    Some(program.unwrap_or_else(|| "KDE".into()))
}

/// Asks the daemon to quit, as `kquitapp6` does: KDE starts it again when needed. The
/// caller checked that no program uses the phone.
pub(super) fn quit(connection: &Connection, daemon: &str) -> bool {
    let service = format!("org.kde.{daemon}");
    let service = Some(service.as_str());
    let modules = connection
        .call_method(
            service,
            "/modules",
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        )
        .and_then(|reply| reply.body().deserialize::<String>());
    match modules {
        Ok(modules) if modules.contains(WATCHES_FILES) => {
            log::info!("{daemon} watches files, and keeps the phone");
            return false;
        }
        Ok(_) => {}
        Err(error) => {
            log::warn!("{daemon} does not say what it does: {error}");
            return false;
        }
    }
    let quit = connection.call_method(
        service,
        "/MainApplication",
        Some("org.qtproject.Qt.QCoreApplication"),
        "quit",
        &(),
    );
    if let Err(error) = &quit {
        log::warn!("{daemon} keeps the phone: {error}");
    }
    quit.is_ok()
}

#[cfg(test)]
#[path = "tests/kiod.rs"]
mod tests;
