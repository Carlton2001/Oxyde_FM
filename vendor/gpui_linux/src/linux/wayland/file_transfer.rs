//! Oxyde: files offered through the file transfer portal, as GTK does. A sandboxed receiver
//! (Flatpak, Snap) gets access to them wherever they are, when its sandbox would not show the
//! path a URI names; any other gets their paths back.
use ashpd::zbus::{
    Connection, Proxy, Result,
    zvariant::{Fd, Value},
};
use std::{
    collections::HashMap,
    fs::File,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Its data is the key of a transfer, with which the receiver asks the portal for the files.
pub(crate) const FILE_TRANSFER_MIME_TYPE: &str = "application/vnd.portal.filetransfer";

/// The most existing files offered this way. The portal takes about 20 ms for each when a
/// sandboxed receiver asks, even one its sandbox shows: Firefox would freeze for that long, and
/// give up after 25 seconds, when their URIs alone give it those it can read at once.
pub(super) const MOST_FILES: usize = 500;

/// How many descriptors one message carries, as GTK and KDE send them: D-Bus limits them.
const BATCH: usize = 16;

/// Kept until the end: the portal forgets the transfers of a connection that closes.
static CONNECTION: OnceLock<Connection> = OnceLock::new();

/// Gives `paths` to the portal, then writes to `pipe` the key of their transfer: nothing when
/// the portal is missing or refuses them. Neither the disk nor the bus is waited for here.
pub(super) fn send(paths: Vec<PathBuf>, pipe: File) {
    let spawned = std::thread::Builder::new()
        .name("file transfer".into())
        .spawn(move || {
            if let Err(error) = smol::block_on(transfer(&paths, pipe)) {
                log::warn!("Cannot offer files through the file transfer portal: {error}");
            }
        });
    if let Err(error) = spawned {
        log::warn!("Cannot offer files through the file transfer portal: {error}");
    }
}

async fn transfer(paths: &[PathBuf], mut pipe: File) -> Result<()> {
    let connection = match CONNECTION.get() {
        Some(connection) => connection,
        None => {
            let connection = Connection::session().await?;
            CONNECTION.get_or_init(|| connection)
        }
    };
    let portal = Proxy::new(
        connection,
        "org.freedesktop.portal.Documents",
        "/org/freedesktop/portal/documents",
        "org.freedesktop.portal.FileTransfer",
    )
    .await?;
    // One file that cannot be written refuses a whole transfer meant for writing.
    let key = match register(&portal, paths, true).await {
        Ok(key) => key,
        Err(_) => register(&portal, paths, false).await?,
    };
    // A receiver that gave up leaves a transfer that nothing would end.
    if pipe.write_all(key.as_bytes()).is_err() {
        stop(&portal, &key).await;
    }
    Ok(())
}

/// The key of a transfer of `paths`, which ends once a receiver took them.
async fn register(portal: &Proxy<'_>, paths: &[PathBuf], writable: bool) -> Result<String> {
    let options = HashMap::from([
        ("writable", Value::from(writable)),
        ("autostop", Value::from(true)),
    ]);
    let key: String = portal.call("StartTransfer", &(options,)).await?;
    for batch in paths.chunks(BATCH) {
        if let Err(error) = add(portal, &key, batch).await {
            stop(portal, &key).await;
            return Err(error);
        }
    }
    Ok(key)
}

async fn add(portal: &Proxy<'_>, key: &str, paths: &[PathBuf]) -> Result<()> {
    let files = paths
        .iter()
        .map(|path| open(path))
        .collect::<std::io::Result<Vec<_>>>()?;
    let files: Vec<Fd> = files.into_iter().map(Fd::from).collect();
    let options = HashMap::<&str, Value>::new();
    portal.call("AddFiles", &(key, files, options)).await
}

/// Names the file without opening its content, which its owner may not even read.
fn open(path: &Path) -> std::io::Result<std::os::fd::OwnedFd> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(path)?;
    Ok(file.into())
}

async fn stop(portal: &Proxy<'_>, key: &str) {
    let _: Result<()> = portal.call("StopTransfer", &(key,)).await;
}
