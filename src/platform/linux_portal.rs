//! Oxyde as the file chooser applications reach through xdg-desktop-portal: Firefox,
//! Chrome, Electron and Flatpak applications. Three files make it so, as for any portal
//! backend installed for one user: a `.portal` file naming Oxyde's bus name, a D-Bus
//! service file that starts Oxyde without a main window when nothing serves that name,
//! and the FileChooser line of the user's `portals.conf`, which puts Oxyde before the
//! portals it named. Those stay the fallback, and get the line back when the choice is
//! turned off. The portal reads these files when it starts only: each change restarts it,
//! once no application has a session (screen cast, remote desktop) open, here or at
//! Oxyde's next start. Until then a portal
//! started with Oxyde keeps calling it: turned off, Oxyde stays reachable and hands
//! those calls to the portal after it.
mod chooser;
mod conf;
mod forward;
mod guard;
mod pending;

pub(super) use chooser::{FileChooser, PATH};
pub(super) use pending::answering;
use pending::wait_for_replies;
use std::path::{Path, PathBuf};

/// Debug builds are a portal of their own, as they are an instance of their own.
const ID: &str = if cfg!(debug_assertions) {
    "oxyde-devel"
} else {
    "oxyde"
};
pub(super) const NAME: &str = if cfg!(debug_assertions) {
    "org.freedesktop.impl.portal.desktop.oxyde.Devel"
} else {
    "org.freedesktop.impl.portal.desktop.oxyde"
};
const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";
/// The argument the service file starts Oxyde with.
pub(super) const LAUNCH: &str = "--portal";
const FOLDER: &str = "xdg-desktop-portal";
const SERVICE: &str = "xdg-desktop-portal.service";

pub(super) fn launched() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|argument| argument == LAUNCH)
}

/// Whether this start for the portal is to show no window, its last ones having failed.
pub(super) fn relays() -> bool {
    guard::tripped()
}

/// A start for the portal that is to show windows.
pub(super) fn starting() {
    guard::starting();
}

/// Without a window: the portal's calls go to the portal after Oxyde's until none came
/// for 30 seconds.
pub(super) fn relay() {
    log::warn!("Oxyde's last starts for the file chooser ended before a window showed: the portal after Oxyde's answers until one does");
    pending::wait_until_idle(std::time::Duration::from_secs(30));
    log::info!("No file chooser call for 30 seconds: the relay ends");
}

/// The interface thread is failing: applications waiting for one of its windows get
/// the portal after Oxyde's instead, which this waits for, and a later launch starts
/// a new Oxyde.
pub(super) fn hand_off() {
    if !answering() {
        return;
    }
    log::error!("Oxyde's interface failed while applications waited for files: the portal after Oxyde's answers them");
    log::logger().flush();
    super::linux_instance::leave_session();
    pending::fail_interface();
}

/// At exit: the last answers reach their applications, then Oxyde's starts count as
/// working.
pub(super) fn finish() {
    if answering() {
        // Calls left to the portal after Oxyde's may take the user's time; meanwhile a
        // launch starts a new Oxyde.
        super::linux_instance::leave_session();
    }
    wait_for_replies(std::time::Duration::from_secs(2));
    guard::cleared();
}

/// Where xdg-desktop-portal reads its configuration and its portals, for one session.
struct Places {
    config_home: PathBuf,
    config_dirs: Vec<PathBuf>,
    data_home: PathBuf,
    data_dirs: Vec<PathBuf>,
    /// The portal's own `sysconfdir` and `datadir`, which it reads after the others.
    built_in: [PathBuf; 2],
    /// `XDG_CURRENT_DESKTOP`, lowercased as the portal names its files.
    desktops: Vec<String>,
    /// The only folder of portals the portal reads when the system names one (NixOS).
    portal_dir: Option<PathBuf>,
}

fn search_path(variable: &str, default: &str) -> Vec<PathBuf> {
    let value = std::env::var(variable)
        .ok()
        .filter(|value| !value.is_empty());
    value
        .as_deref()
        .unwrap_or(default)
        .split(':')
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

impl Places {
    fn session() -> Option<Self> {
        Some(Self {
            config_home: dirs::config_dir()?,
            config_dirs: search_path("XDG_CONFIG_DIRS", "/etc/xdg"),
            data_home: dirs::data_dir()?,
            data_dirs: search_path("XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
            built_in: ["/etc".into(), "/usr/share".into()],
            desktops: std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .split(':')
                .filter(|desktop| !desktop.is_empty())
                .map(str::to_ascii_lowercase)
                .collect(),
            // NixOS renames the variable its patched portal reads.
            portal_dir: ["XDG_DESKTOP_PORTAL_DIR", "NIX_XDG_DESKTOP_PORTAL_DIR"]
                .into_iter()
                .filter_map(std::env::var_os)
                .map(PathBuf::from)
                .find(|path| path.is_absolute()),
        })
    }

    /// Folders the portal looks for its configuration in, in its order.
    fn config_folders(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.config_home.join(FOLDER)];
        folders.extend(self.config_dirs.iter().map(|folder| folder.join(FOLDER)));
        folders.push(self.built_in[0].join(FOLDER));
        folders.push(self.data_home.join(FOLDER));
        folders.extend(self.data_dirs.iter().map(|folder| folder.join(FOLDER)));
        folders.push(self.built_in[1].join(FOLDER));
        folders
    }

    /// The desktop's own file first, then the generic one.
    fn config_names(&self) -> Vec<String> {
        self.desktops
            .iter()
            .map(|desktop| format!("{desktop}-portals.conf"))
            .chain(["portals.conf".to_owned()])
            .collect()
    }

    fn config_in(&self, folder: &Path) -> Option<PathBuf> {
        self.config_names()
            .into_iter()
            .map(|name| folder.join(name))
            .find(|path| path.is_file())
    }

    /// The configuration the portal reads: the first folder holding one decides.
    fn config(&self) -> Option<PathBuf> {
        self.config_folders()
            .iter()
            .find_map(|folder| self.config_in(folder))
    }

    /// The user's configuration Oxyde edits: the one they have, or a new one for the desktop.
    fn user_config(&self) -> PathBuf {
        let folder = self.config_home.join(FOLDER);
        self.config_in(&folder)
            .unwrap_or_else(|| folder.join(&self.config_names()[0]))
    }

    fn portal_folders(&self) -> Vec<PathBuf> {
        if let Some(folder) = &self.portal_dir {
            return vec![folder.clone()];
        }
        std::iter::once(&self.data_home)
            .chain(&self.data_dirs)
            .chain([&self.built_in[1]])
            .map(|folder| folder.join(FOLDER).join("portals"))
            .collect()
    }

    fn portal_file(&self) -> PathBuf {
        self.data_home
            .join(FOLDER)
            .join("portals")
            .join(format!("{ID}.portal"))
    }

    /// Whether the portal finds Oxyde's `.portal` file: the one Oxyde writes, unless the
    /// system confines the portal to a folder of its own, where only a package puts one.
    fn portal_found(&self) -> bool {
        self.portal_folders()
            .iter()
            .any(|folder| folder.join(format!("{ID}.portal")).is_file())
    }

    /// Whether Oxyde can become the file chooser: the portal reads the folder Oxyde
    /// writes in, or already lists Oxyde.
    fn portal_reachable(&self) -> bool {
        self.portal_folders()
            .iter()
            .any(|folder| self.portal_file().parent() == Some(folder.as_path()))
            || self.portal_found()
    }

    /// Whether the portal would ask Oxyde first for a file.
    fn named(&self) -> bool {
        self.config()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .is_some_and(|text| conf::portals(&text).first().map(String::as_str) == Some(ID))
    }
}

/// The program the bus starts: the desktop entry's, which survives updates, or the
/// build itself during development.
fn executable() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        std::env::current_exe().ok()
    } else {
        super::linux_gio::applications::oxyde_executable()
    }
}

fn portal_file() -> String {
    format!("[portal]\nDBusName={NAME}\nInterfaces={INTERFACE};\n")
}

fn service_name() -> String {
    format!("{NAME}.service")
}

/// Whether Oxyde chooses files; None without a portal, or a program to start for it.
pub(super) fn state() -> Option<bool> {
    let places = Places::session()?;
    if !places.portal_folders().iter().any(|folder| folder.is_dir()) || !places.portal_reachable() {
        return None;
    }
    executable()?;
    Some(places.named() && places.portal_found())
}

/// The portal after Oxyde's for FileChooser, by its bus name.
fn fallback() -> Option<String> {
    let places = Places::session()?;
    let text = std::fs::read_to_string(places.config()?).ok()?;
    let folders = places.portal_folders();
    conf::portals(&text)
        .into_iter()
        .filter(|id| id != ID && id != "*" && id != "none")
        .find_map(|id| {
            folders.iter().find_map(|folder| {
                let text = std::fs::read_to_string(folder.join(format!("{id}.portal"))).ok()?;
                backend_name(&text)
            })
        })
}

/// The bus name a `.portal` file gives, when it implements FileChooser.
fn backend_name(text: &str) -> Option<String> {
    let entry = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim())
        })
    };
    entry("Interfaces")?
        .split(';')
        .any(|interface| interface.trim() == INTERFACE)
        .then(|| entry("DBusName").map(str::to_owned))
        .flatten()
}

/// Writes `contents` atomically in place of the file `path` leads to, links kept.
fn replace(path: &Path, contents: &str) -> std::io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let folder = target
        .parent()
        .ok_or_else(|| std::io::Error::other("No parent folder"))?;
    std::fs::create_dir_all(folder)?;
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut temporary, contents.as_bytes())?;
    temporary.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

/// Whether the file changed.
fn write(path: &Path, contents: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == contents) {
        return Ok(false);
    }
    replace(path, contents)?;
    Ok(true)
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Puts Oxyde first in the user's configuration, or takes it out. Without a file of
/// their own, the user gets a copy of the one the portal read, which goes again once
/// Oxyde is out of it and nothing else changed.
fn edit_config(places: &Places, enabled: bool) -> std::io::Result<()> {
    let path = places.user_config();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        Err(_) if !enabled => return Ok(()),
        Err(_) => match places.config() {
            Some(source) => conf::created(
                &source.to_string_lossy(),
                &std::fs::read_to_string(&source)?,
            ),
            None => conf::created_alone(),
        },
    };
    let edited = if enabled {
        conf::with_portal(&text, ID)
    } else {
        conf::without_portal(&text, ID)
    };
    if !enabled {
        // Left behind, it would hide a configuration the system gets later.
        if conf::empty_creation(&edited) {
            return remove(&path);
        }
        if let Some((source, rest)) = conf::creation(&edited) {
            if std::fs::read_to_string(source)
                .is_ok_and(|original| original.trim_end() == rest.trim_end())
            {
                return remove(&path);
            }
        }
    }
    if edited != text {
        replace(&path, &edited)?;
    }
    Ok(())
}

/// Answers for the portal on the session's connection, or lets the name go.
pub(super) fn serve(enabled: bool) {
    super::linux_instance::own_name(NAME, enabled);
}

const PORTAL: &str = "org.freedesktop.portal.Desktop";
/// The bus names of the portals that implement interfaces, Oxyde's among them.
const BACKENDS: &str = "org.freedesktop.impl.portal.desktop.";
/// Where a portal exports applications' sessions (screen casts, remote desktops), each
/// under its sender. A restart would end them.
const SESSIONS: &str = "/org/freedesktop/portal/desktop/session";
const SYSTEMD: &str = "org.freedesktop.systemd1";

/// The child objects introspection data lists.
fn children(xml: &str) -> Vec<String> {
    xml.split("<node name=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A session GTK 4 applications hold for their whole life, to learn of the session's
/// end (Inhibit's `CreateMonitor`, token `gtk` and digits). Waiting for those would
/// never restart the portal; a restart only leaves them unwarned of a logout.
fn lifelong_session(token: &str) -> bool {
    token
        .strip_prefix("gtk")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn portal_running(connection: &zbus::blocking::Connection) -> bool {
    let running = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(PORTAL,),
        )
        .and_then(|reply| reply.body().deserialize::<bool>());
    matches!(running, Ok(true))
}

/// Whether a session would end with the portal, or a call Oxyde answers. Asked of the
/// portals that implement sessions, which hold only those in progress.
///
/// Requests do not count: nothing tells a dialog from an inhibition, which Firefox
/// holds as long as it plays sound, nor from one a backend kept after a restart, and
/// waiting for those would keep Oxyde's change out of the portal for hours. A dialog
/// another application has open as the option changes goes unanswered. A portal that
/// is not running has nothing to lose; asking it would start it.
fn portal_in_use(connection: &zbus::blocking::Connection) -> bool {
    if !portal_running(connection) {
        return false;
    }
    if pending::answering() {
        return true;
    }
    let mut backends = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .and_then(|reply| reply.body().deserialize::<Vec<String>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.starts_with(BACKENDS) && name != NAME);
    let below = |backend: &str, path: &str| {
        connection
            .call_method(
                Some(backend),
                path,
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .and_then(|reply| reply.body().deserialize::<String>())
            .map(|xml| children(&xml))
            .unwrap_or_default()
    };
    backends.any(|backend| {
        below(&backend, SESSIONS).iter().any(|sender| {
            below(&backend, &format!("{SESSIONS}/{sender}"))
                .iter()
                .any(|token| !lifelong_session(token))
        })
    })
}

/// When the running portal started, in microseconds since the epoch: systemd's
/// `ActiveEnterTimestamp` of its unit.
fn portal_started(connection: &zbus::blocking::Connection) -> Option<u64> {
    let unit = connection
        .call_method(
            Some(SYSTEMD),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "GetUnit",
            &(SERVICE,),
        )
        .ok()?
        .body()
        .deserialize::<zbus::zvariant::OwnedObjectPath>()
        .ok()?;
    let started = connection
        .call_method(
            Some(SYSTEMD),
            unit.as_str(),
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.systemd1.Unit", "ActiveEnterTimestamp"),
        )
        .ok()?
        .body()
        .deserialize::<zbus::zvariant::OwnedValue>()
        .ok()?;
    u64::try_from(started).ok().filter(|&started| started > 0)
}

/// Restarts the portal once nothing is using it, from a thread of its own. Past an hour
/// in use, or once Oxyde ends, the next start of Oxyde tries again.
fn restart_portal_when_idle() {
    static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WAITING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let waiter = std::thread::Builder::new()
        .name("portal-restart".into())
        .spawn(|| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3600);
            let mut waited = false;
            loop {
                let in_use = super::linux_instance::connection().is_some_and(portal_in_use);
                if !in_use {
                    if restart_portal() {
                        settle(true);
                    }
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    log::warn!("{SERVICE} stayed in use; Oxyde restarts it at its next start");
                    break;
                }
                if !waited {
                    log::info!("{SERVICE} is in use; it restarts for the file chooser once free");
                    waited = true;
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
            WAITING.store(false, std::sync::atomic::Ordering::Release);
        });
    if let Err(error) = waiter {
        WAITING.store(false, std::sync::atomic::Ordering::Release);
        log::warn!("Cannot wait to restart {SERVICE}: {error}");
    }
}

/// The portal reads its configuration and portals only when it starts. Whether it
/// restarted.
fn restart_portal() -> bool {
    let Some(connection) = super::linux_instance::connection() else {
        return false;
    };
    let restarted = connection.call_method(
        Some(SYSTEMD),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        "RestartUnit",
        &(SERVICE, "replace"),
    );
    match restarted {
        Ok(_) => {
            log::info!("{SERVICE} restarted for the file chooser");
            true
        }
        Err(error) => {
            log::warn!(
                "Cannot restart {SERVICE}; the file chooser changes at the next session: {error}"
            );
            false
        }
    }
}

/// Records when Oxyde last changed what the portal reads, in its cache folder: a portal
/// started before has the configuration as it was.
fn changed_path() -> Option<PathBuf> {
    Some(crate::app_paths::cache_dir()?.join(format!("{ID}-portal-changed")))
}

fn mark_changed() {
    let Some(path) = changed_path() else { return };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, ""));
    if let Err(error) = written {
        log::warn!("Cannot record the file chooser's change: {error}");
    }
}

/// When Oxyde last changed what the portal reads, in microseconds since the epoch.
fn changed_at() -> Option<u64> {
    let modified = std::fs::metadata(changed_path()?).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(since.as_micros()).ok()
}

/// Whether the running portal started before Oxyde's last change. Without systemd's
/// clock, nothing can restart it either.
fn portal_outdated(connection: &zbus::blocking::Connection) -> bool {
    portal_running(connection)
        && matches!(
            (portal_started(connection), changed_at()),
            (Some(started), Some(changed)) if started < changed
        )
}

/// Brings the portal and the service in line with the configuration: a portal started
/// before Oxyde's last change restarts once free (not from a start for one of its calls,
/// which a restart would take from its application), and `restarted` tells it just did.
/// Turned off, Oxyde stays reachable while the portal still has it, and hands its calls
/// on; then the service that starts Oxyde for the portal goes, and the name with it.
fn settle(restarted: bool) {
    let Some(connection) = super::linux_instance::connection() else {
        return;
    };
    let outdated = !restarted && portal_outdated(connection);
    if outdated && !launched() {
        restart_portal_when_idle();
    }
    let Some(service) = super::linux_instance::service_path(&service_name()) else {
        return;
    };
    if chosen() || !service.is_file() {
        return;
    }
    if outdated {
        serve(true);
        return;
    }
    if let Err(error) = super::linux_instance::remove_service(&service_name()) {
        log::warn!("Cannot remove the file chooser service: {error}");
        return;
    }
    super::linux_instance::reload_services();
    serve(false);
    log::info!("The portal no longer calls Oxyde for files");
}

/// Whether the portal asks Oxyde first for files, as the configuration now says.
pub(super) fn chosen() -> bool {
    Places::session().is_some_and(|places| places.named())
}

pub(super) fn set(enabled: bool) -> Result<(), String> {
    let places = Places::session().ok_or("No user folders")?;
    let failed = |error: std::io::Error| error.to_string();
    if enabled {
        let executable = executable().ok_or("No Oxyde program to start for the portal")?;
        write(&places.portal_file(), &portal_file()).map_err(failed)?;
        let service = super::linux_instance::service_file(NAME, &executable, Some(LAUNCH));
        super::linux_instance::write_service(&service_name(), &service).map_err(failed)?;
        edit_config(&places, true).map_err(failed)?;
        super::linux_instance::reload_services();
        serve(true);
    } else {
        edit_config(&places, false).map_err(failed)?;
        remove(&places.portal_file()).map_err(failed)?;
    }
    mark_changed();
    settle(false);
    Ok(())
}

/// At startup, while the portal names Oxyde: files an update or a cleanup changed are
/// written again, and this Oxyde answers for the portal.
pub(super) fn follow() {
    let Some(places) = Places::session() else {
        return;
    };
    if !places.named() {
        settle(false);
        return;
    }
    let Some(executable) = executable() else {
        return;
    };
    let portal_changed = write(&places.portal_file(), &portal_file()).unwrap_or_else(|error| {
        log::warn!("Cannot write the file chooser portal: {error}");
        false
    });
    let service = super::linux_instance::service_file(NAME, &executable, Some(LAUNCH));
    match super::linux_instance::write_service(&service_name(), &service) {
        Ok(true) => super::linux_instance::reload_services(),
        Ok(false) => {}
        Err(error) => log::warn!("Cannot write the file chooser service: {error}"),
    }
    serve(true);
    if portal_changed {
        mark_changed();
    }
    settle(false);
}

#[cfg(test)]
#[path = "linux_portal/tests/places.rs"]
mod tests;
