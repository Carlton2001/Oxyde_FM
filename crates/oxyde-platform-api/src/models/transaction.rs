/// Journal snapshot without a long-lived handle: no file locks or delayed deletion.
/// Identifiers may still be reused after deletion; creation time is an extra check,
/// not a cryptographic proof that metadata cannot be forged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryFileIdentity {
    identity: crate::platform::FileIdentity,
    created: Option<std::time::SystemTime>,
}

impl HistoryFileIdentity {
    pub fn from_file(file: &std::fs::File) -> std::io::Result<Self> {
        let identity = crate::platform::platform().file_identity(file)?;
        // The WebDAV redirector applies a copied creation date only once the file is
        // closed: on a volume identified by path, the date would change under the proof.
        // An exFAT folder takes a new creation date on each rename inside it.
        if identity.is_path() || identity.creation_moves() {
            return Ok(Self {
                identity,
                created: None,
            });
        }
        let created = file.metadata()?.created();
        #[cfg(target_os = "windows")]
        let created = Some(created?);
        // Unix file systems without birth time, such as ntfs-3g, rely on the identifier.
        #[cfg(not(target_os = "windows"))]
        let created = created.ok();
        Ok(Self { identity, created })
    }

    pub fn volume(&self) -> u64 {
        self.identity.volume()
    }

    /// Derived from the path (WebDAV): a rename changes it.
    pub fn follows_path(&self) -> bool {
        self.identity.is_path()
    }

    pub fn matches(&self, file: &std::fs::File) -> std::io::Result<bool> {
        Ok(*self == Self::from_file(file)?)
    }
}

/// Shared journal value so rollback can refresh an exclusively recreated directory,
/// including during unwinding. Clones never retain a filesystem handle.
#[derive(Debug, Clone)]
pub struct HistoryDirectoryIdentity {
    current: std::sync::Arc<std::sync::Mutex<Option<HistoryFileIdentity>>>,
}

/// A Move or Rename proof follows the logical file through cross-volume publication,
/// rollback, and the new names of a phone's file. It is shared by history snapshots and never retains a file handle.
pub type HistoryMoveIdentity = HistoryDirectoryIdentity;

/// A link removed by Undo and restored by rollback gets a new identifier.
pub type HistoryLinkIdentity = HistoryDirectoryIdentity;

impl HistoryDirectoryIdentity {
    /// No object exists yet: only an exclusive journal creation may supply its proof.
    pub fn vacant() -> Self {
        Self {
            current: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    pub fn from_file(file: &std::fs::File) -> std::io::Result<Self> {
        Ok(Self {
            current: std::sync::Arc::new(std::sync::Mutex::new(Some(
                HistoryFileIdentity::from_file(file)?,
            ))),
        })
    }

    pub fn snapshot(&self) -> Option<HistoryFileIdentity> {
        // The value is a copy: a panic elsewhere cannot leave it half written, and a
        // poisoned lock must not abort the process from HistoryManager's Drop.
        *self
            .current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn refresh_from_file(&self, file: &std::fs::File) -> std::io::Result<()> {
        let captured = HistoryFileIdentity::from_file(file);
        // A failed capture invalidates the old proof; it must never be reused.
        self.refresh(captured.as_ref().ok().copied());
        captured.map(|_| ())
    }

    /// Takes the proof a rename captured through the handle it used, none if it could not.
    pub fn refresh(&self, captured: Option<HistoryFileIdentity>) {
        *self
            .current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = captured;
    }
}

impl From<HistoryFileIdentity> for HistoryDirectoryIdentity {
    fn from(captured: HistoryFileIdentity) -> Self {
        let identity = Self::vacant();
        identity.refresh(Some(captured));
        identity
    }
}

/// A deletion records the object before the Shell call. Shared phase tracking
/// preserves completed effects when a batch fails and history remains reserved.
#[derive(Debug, Clone)]
pub struct HistoryDeletedItem {
    /// As `path_text::encode` writes it: decoded to reach the item.
    pub path: String,
    pub identity: Option<HistoryFileIdentity>,
    #[cfg(target_os = "windows")]
    restored: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(target_os = "windows")]
    partial: std::sync::Arc<std::sync::Mutex<Vec<HistoryDeletedItem>>>,
    /// Back from the Recycle Bin without all the rights its folder gives.
    #[cfg(target_os = "windows")]
    rights_left: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The freedesktop trash entry holding the item, its content path; Redo files the
    /// item under a new one.
    #[cfg(not(target_os = "windows"))]
    content: std::sync::Arc<std::sync::Mutex<Option<std::path::PathBuf>>>,
}
#[cfg(not(target_os = "windows"))]
impl HistoryDeletedItem {
    pub fn trashed(
        path: String,
        identity: HistoryFileIdentity,
        content: std::path::PathBuf,
    ) -> Self {
        Self {
            path,
            identity: Some(identity),
            content: std::sync::Arc::new(std::sync::Mutex::new(Some(content))),
        }
    }
    /// Where the item lies in the trash, until Undo restores it.
    pub fn content(&self) -> Option<std::path::PathBuf> {
        self.content
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn set_content(&self, content: Option<std::path::PathBuf>) {
        *self.content.lock().unwrap_or_else(|p| p.into_inner()) = content;
    }
}
#[cfg(target_os = "windows")]
impl HistoryDeletedItem {
    pub fn new(path: String, identity: Option<HistoryFileIdentity>) -> Self {
        Self {
            path,
            identity,
            restored: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            partial: Default::default(),
            rights_left: Default::default(),
        }
    }
    pub fn is_restored(&self) -> bool {
        self.restored.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn set_restored(&self, value: bool) {
        self.restored
            .store(value, std::sync::atomic::Ordering::Release);
    }
    pub fn set_rights_left(&self, value: bool) {
        self.rights_left
            .store(value, std::sync::atomic::Ordering::Release);
    }
    /// The items among it and its separately recycled contents whose rights were left.
    pub fn rights_left(&self) -> Vec<String> {
        let left = self.rights_left.load(std::sync::atomic::Ordering::Acquire);
        let own = left.then(|| self.path.clone());
        let held = self.partial();
        own.into_iter()
            .chain(held.iter().flat_map(Self::rights_left))
            .collect()
    }
    pub fn remember_partial(&self, effects: Vec<Self>) {
        self.partial
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .extend(effects);
    }
    pub fn partial(&self) -> Vec<Self> {
        self.partial
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    pub fn discard_restored_partial(&self) {
        self.partial
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|entry| !entry.is_restored());
    }
}
