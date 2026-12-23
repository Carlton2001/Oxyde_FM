//! Passwords of encrypted archives. The parent keeps each one in memory for its archive
//! until Oxyde exits; a worker receives the one for its request on its standard input,
//! never in its arguments. Nothing here is written to configuration or logs.
use crate::systems::file_ops::archives::ArchiveContext;
pub use oxyde_archive_protocol::utils::archive_password::{
    receive, send, ArchiveSecret, MAX_BYTES,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Each password under its archive's key, with the key it was remembered under.
type Store = HashMap<PathBuf, (ArchiveSecret, PathBuf)>;

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(Default::default)
}

/// The archive as the store knows it. Operations open a canonical path, which Windows
/// writes `\\?\C:\…`, while the dialog names the displayed one: both find the same entry.
fn key(archive: &Path) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let text = archive.to_string_lossy().replace('/', r"\");
        let text = match text.strip_prefix(r"\\?\UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => text
                .strip_prefix(r"\\?\")
                .map_or_else(|| text.clone(), str::to_owned),
        };
        PathBuf::from(text.to_lowercase())
    }
    #[cfg(not(target_os = "windows"))]
    archive.to_path_buf()
}

/// Whether two paths name one archive for the store.
pub(crate) fn same_archive(left: &Path, right: &Path) -> bool {
    left == right || key(left) == key(right)
}

/// Remembers `secret` for `archive` until Oxyde exits, under the displayed path
/// and the resolved one operations open: a mapped drive's share, a SUBST
/// target, links followed. Resolving reads the disk: never on the UI thread.
pub fn remember(archive: &Path, secret: ArchiveSecret) {
    let resolved = std::fs::canonicalize(archive).ok();
    remember_as(archive, resolved.as_deref(), secret);
}

fn remember_as(archive: &Path, resolved: Option<&Path>, secret: ArchiveSecret) {
    let origin = key(archive);
    let names = [Some(archive), resolved];
    let resolved = resolved.map(key);
    if let Ok(mut store) = store().lock() {
        forget_in(&mut store, &origin);
        if let Some(resolved) = resolved.filter(|resolved| *resolved != origin) {
            store.insert(resolved, (secret.clone(), origin.clone()));
        }
        store.insert(origin.clone(), (secret, origin));
    }
    // After the store: an index read with the previous password is dropped or refused.
    for name in names.into_iter().flatten() {
        crate::systems::archive_index::forget(name);
    }
}

/// Forgets the password found for `archive` under every path it was remembered.
pub fn forget(archive: &Path) {
    if let Ok(mut store) = store().lock() {
        forget_in(&mut store, &key(archive));
    }
    crate::systems::archive_index::forget(archive);
}

fn forget_in(store: &mut Store, key: &Path) {
    if let Some((_, origin)) = store.remove(key) {
        store.retain(|_, (_, other)| *other != origin);
    }
}

/// The password remembered by the parent.
pub fn for_archive(archive: &Path) -> Option<ArchiveSecret> {
    store()
        .lock()
        .ok()?
        .get(&key(archive))
        .map(|(secret, _)| secret.clone())
}

/// The context an operation carries for `secret`, opaque to the engine.
pub fn context(secret: Option<ArchiveSecret>) -> ArchiveContext {
    secret.map(ArchiveContext::new).unwrap_or_default()
}

/// The password an operation's context carries, if any.
pub fn from_context(context: &ArchiveContext) -> Option<ArchiveSecret> {
    context.get::<ArchiveSecret>().cloned()
}

#[cfg(test)]
#[path = "archive_password/tests/storage.rs"]
mod tests;
