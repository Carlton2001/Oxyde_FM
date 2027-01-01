mod administrator;
pub mod file_drag;
mod file_names;
pub use administrator::{
    holds_system_folder, is_system_folder, leads_to_system_folder, Administrator,
    AdministratorError, BatchControl, BatchOutcome, ProtectedChange, ProtectedCopy,
    ProtectedRemoval,
};
pub use file_drag::{
    DragExtraction, DropStaging, FileDragFeedback, FileDragItems, FileDropEffect, FileDropPhase,
    NativeFileDrop, PromisedFiles, PromisedOutcome, StagingRecord, StreamedFiles,
    DRAG_EXTRACTION_TYPES,
};
mod memory;
pub mod viewer_media;
pub use file_names::FileNameRules;
pub use memory::ProcessMemorySnapshot;
pub use viewer_media::{
    decode_media_info, decode_media_report, encode_media_info, encode_media_report, MediaInfo,
    ViewerMediaCommand, MAX_VOLUME, MEDIA_ENDED, MEDIA_FAILED, MEDIA_INFO, MEDIA_LOADING,
    MEDIA_PAUSED, MEDIA_PLAYING, MEDIA_REPORT_BYTES,
};
mod clipboard_image;
mod file_clipboard;
mod link_target;
mod portable;
mod programs;
mod quick_access;
mod remote;
mod volumes;
pub use clipboard_image::ClipboardImage;
pub use file_clipboard::{ClipboardPicture, FileClipboard};
pub use link_target::{LinkTarget, NewLinkContent};
pub use portable::{NewPortableFile, PortableContent, PortableSession};
pub use programs::{
    undisguised, DropOnFile, FileSlot, Launch, Program, ProgramKind, ProgramStamp, ProgramTerminal,
    RunBlock, RunError,
};
pub use quick_access::QuickAccess;
pub use remote::{PasswordSave, RemoteAnswer, RemoteError, RemoteLocation, RemotePrompt};
pub use volumes::{
    DriveActions, PasswordForm, UnmountedVolume, VeraCryptOptions, VolumeError, VolumeSpace,
    Volumes, WriteProtection,
};

#[derive(Debug)]
pub enum NetworkDisconnectError {
    Busy,
    Other(String),
}

/// Extended attributes a copy keeps, by name: `user.*` and POSIX ACLs on Linux.
#[derive(Debug, Clone, Default)]
pub struct ExtendedAttributes(pub Vec<(std::ffi::OsString, Vec<u8>)>);

/// What a copy keeps of a source directory, read before its listing changes it.
#[derive(Debug, Clone)]
pub struct DirectoryAttributes {
    pub metadata: std::fs::Metadata,
    /// The permissions to give, where they are not those of `metadata`: what an archive says of
    /// a folder that has to stay open meanwhile. Of no effect on Windows.
    pub mode: Option<u32>,
    pub extended: ExtendedAttributes,
}

mod thread_priority;
pub use thread_priority::{
    apply_thread_priority, current_thread_priority, follow_turbo_priority, RestoreNormalPriority,
    ThreadPriority,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct MountedDiskImage {
    pub image_path: String,
    pub roots: Vec<String>,
    /// Other spellings of `image_path`: other mount points of its volume, SUBST
    /// and mapped drive letters.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Native identity of a selected trash payload, resolved on a background worker.
#[derive(Debug, Clone)]
pub struct TrashTransferEntry {
    pub path: std::path::PathBuf,
    pub original_path: std::path::PathBuf,
    pub metadata_path: std::path::PathBuf,
    pub metadata_identity: crate::models::transaction::HistoryFileIdentity,
    pub metadata_hash: String,
}

/// A detached sidecar remains bound to its captured contents and object.
#[derive(Debug)]
pub struct DetachedTrashMetadata {
    pub source: std::path::PathBuf,
    pub backup: std::path::PathBuf,
    pub identity: crate::models::transaction::HistoryMoveIdentity,
    pub hash: String,
}

#[derive(Clone, Copy)]
pub enum SystemExecutable {
    PowerShell,
    Explorer,
}

/// Opaque identity of an opened file or directory. Keep a handle alive while comparing it
/// across an operation so a deleted file's identifier cannot be reused. On Windows, `kind`
/// gives the source: 1 the 128-bit file ID, 2 the 64-bit index, 3 a volume root without ID,
/// 4 the path, on a network volume that provides no ID (WebDAV), 5 the ID of a file of WSL,
/// whose creation date moves when it is read. On Linux, 3 is the inode and 5 the inode of a
/// folder whose creation time renames inside it reset (exFAT).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FileIdentity {
    volume: u64,
    value: [u8; 16],
    kind: u8,
}

impl FileIdentity {
    pub fn volume(&self) -> u64 {
        self.volume
    }
    pub fn from_native(volume: u64, value: [u8; 16], kind: u8) -> Self {
        Self {
            volume,
            value,
            kind,
        }
    }

    /// Derived from the path (kind 4): it follows the name, not the object.
    pub fn is_path(&self) -> bool {
        self.kind == 4
    }

    /// Whether both have one number on two volumes: a file of a server mounted twice, or two
    /// files by chance.
    pub fn same_number_elsewhere(&self, other: &Self) -> bool {
        self.volume != other.volume && self.kind == other.kind && self.value == other.value
    }

    /// Whether the object's creation time can change under it, so it proves nothing.
    pub(crate) fn creation_moves(&self) -> bool {
        self.kind == 5
    }
}

/// The last change of a file, as its file system tells it: equal twice, nothing wrote the
/// file in between.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FileChange {
    /// Moved by every write, and by a program that sets the modification date back.
    pub time: std::time::SystemTime,
    pub proof: ChangeProof,
}

/// What still tells a change once a program has restored [`FileChange::time`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChangeProof {
    /// Nothing else is needed: only the kernel sets that time.
    Kernel,
    /// The file's number in its volume's change journal, which only grows.
    Journal(i64),
    /// Without a journal, a hash of both ends of the content. A change limited to the middle
    /// of the file, with its size kept and all its dates restored, does not show.
    Ends([u8; 32]),
}

/// The file system and mount an item lies on: a walk that stays on its own never counts
/// another file system nor a folder bind-mounted inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountPlace {
    device: u64,
    /// Unknown where the system does not tell mounts apart.
    mount: Option<u64>,
}

impl MountPlace {
    pub fn new(device: u64, mount: Option<u64>) -> Self {
        Self { device, mount }
    }

    /// Whether `inner` lies on this file system and, when both are known, this mount.
    pub fn holds(self, inner: MountPlace) -> bool {
        self.device == inner.device
            && match (self.mount, inner.mount) {
                (Some(own), Some(other)) => own == other,
                _ => true,
            }
    }
}

/// How a native copy produced its output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transferred {
    /// Read from the source and written, as far as the system tells.
    Bytes,
    /// The output shares the source's own blocks on the volume: nothing was rewritten.
    Shared,
}

type EnterBrokerIo = dyn Fn() -> std::io::Result<IoCancellationGuard> + Send + Sync;
/// The broker I/O scopes of a thread, for its helpers: what stops its I/O stops theirs.
#[doc(hidden)]
#[derive(Clone)]
pub struct SharedBrokerIo(std::sync::Arc<EnterBrokerIo>);
impl SharedBrokerIo {
    pub fn new(
        enter: impl Fn() -> std::io::Result<IoCancellationGuard> + Send + Sync + 'static,
    ) -> Self {
        Self(std::sync::Arc::new(enter))
    }
    /// Called on the helper, whose I/O can be stopped until the guard is dropped.
    pub fn enter(&self) -> std::io::Result<IoCancellationGuard> {
        (self.0)()
    }
}

/// Keeps a platform cancellation monitor alive only for its owning I/O scope,
/// or holds back its requests for the duration of a cleanup section.
#[doc(hidden)]
pub struct IoCancellationGuard {
    state: Box<dyn std::any::Any>,
}
impl IoCancellationGuard {
    /// Holds `state` until the guard is dropped.
    pub fn new(state: impl std::any::Any) -> Self {
        Self {
            state: Box::new(state),
        }
    }

    /// The held state, for the platform that built the guard to inspect.
    pub fn state(&self) -> &dyn std::any::Any {
        self.state.as_ref()
    }
}

/// The item receipt is independent of a later failure of the native operation.
#[derive(Debug, Default)]
pub struct ShellDeleteOutcome {
    pub completed: bool,
    pub error: Option<String>,
    /// Confirmed descendants, including separately recycled payloads.
    pub effects: Vec<crate::models::transaction::HistoryDeletedItem>,
    /// Completed without the Recycle Bin destination that was asked for: the item
    /// is gone for good and must not be journaled as restorable.
    pub destroyed: bool,
}

#[derive(Clone)]
pub struct ShellDeleteControl {
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub pause: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub turbo: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Asked at native checkpoints whether the deletion may go on. May block.
    pub allowed: Option<std::sync::Arc<dyn Fn() -> bool + Send + Sync>>,
}
impl ShellDeleteControl {
    /// Re-evaluated at native checkpoints, so Turbo also reaches folder recycling.
    pub fn follow_turbo(&self) {
        follow_turbo_priority(
            self.turbo.load(std::sync::atomic::Ordering::Relaxed),
            ThreadPriority::Normal,
        );
    }
}
/// Keeps the selected archive and its ancestors retained for a parser session.
#[doc(hidden)]
pub struct RetainedArchiveSource {
    pub file: std::fs::File,
    _parents: crate::systems::path_parents::HeldParents,
}

impl ShellDeleteOutcome {
    pub fn from_result(result: Result<(), String>) -> Self {
        Self {
            completed: result.is_ok(),
            error: result.err(),
            effects: Vec::new(),
            destroyed: false,
        }
    }
}

/// What Oxyde lists in the menu of its taskbar button, in the user's language.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskbarMenu {
    /// The title above Oxyde's favorite folders.
    pub favorites_category: String,
    /// Name and path of each favorite folder, listed first.
    pub favorites: Vec<(String, String)>,
    /// The title above the pinned folders.
    pub pinned_category: String,
    /// Name and path of each pinned folder that is not a favorite.
    pub pinned: Vec<(String, String)>,
    /// The task that opens another main window.
    pub new_window: String,
}

/// What another process asks the running Oxyde to show: a second launch, a program
/// calling FileManager1 such as a browser's « Show in folder », or the desktop portal
/// asking for a file on behalf of an application.
#[derive(Debug)]
pub enum InstanceRequest {
    /// Folders, each in a new tab; none only brings the window forward.
    Folders(Vec<String>),
    /// A launch that names nothing: another main window, as Explorer opens one.
    NewWindow,
    /// Items selected in their folder, one tab per folder.
    Items(Vec<String>),
    /// Items whose Properties window opens.
    Properties(Vec<String>),
    /// Files to open, or where to save, chosen in a window of its own.
    ChooseFile(Box<FileChooserRequest>),
}

/// One rule of a file chooser's type filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypePattern {
    /// A shell pattern on the name, such as `*.png`, case kept.
    Glob(String),
    /// A MIME type, such as `image/png` or `image/*`.
    MimeType(String),
}

/// A named choice of file types the application offers, such as "Images".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTypeFilter {
    pub name: String,
    pub patterns: Vec<FileTypePattern>,
}

/// What the application asks the file chooser for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileChooserPurpose {
    /// Files or folders to open.
    Open,
    /// Where to save a file, starting from the name proposed, possibly empty.
    Save { name: String },
    /// A folder to save files in, under these names.
    SaveFiles { names: Vec<std::ffi::OsString> },
}

/// A question the application asks beside the files, such as an encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChooserChoice {
    pub id: String,
    pub label: String,
    /// The answers offered, by id and label; none for a checkbox, answered
    /// `"true"` or `"false"`.
    pub options: Vec<(String, String)>,
    /// The answer given first, one of the options.
    pub initial: String,
}

/// A text field an application adds beside the files (Windows' edit boxes): its
/// text goes back with the choice, as a choice's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChooserField {
    pub id: String,
    pub label: String,
    pub text: String,
}

/// A folder an application adds to the places, at their start or their end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChooserPlace {
    pub path: std::path::PathBuf,
    pub first: bool,
}

/// What only some applications ask of their dialog, Windows' options for the most
/// part; the default asks none of it and keeps the chooser's own behavior.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChooserExtras {
    /// The application's labels for the name field and for Cancel.
    pub name_label: Option<String>,
    pub cancel_label: Option<String>,
    /// Hidden and system files are listed from the start.
    pub show_hidden: bool,
    /// A file saved over is replaced without asking.
    pub no_overwrite_prompt: bool,
    /// A name saved must have an extension of the type filter shown, which is added.
    pub strict_types: bool,
    /// A read-only file or folder cannot be saved to.
    pub refuse_read_only: bool,
    /// The button waits for the user to browse, select or type.
    pub needs_interaction: bool,
    /// The user's pinned places are left out.
    pub hide_pinned: bool,
    pub places: Vec<FileChooserPlace>,
    /// Who asks, to start where that application last chose: its own key, else none.
    pub client: Option<String>,
    /// The folder to start in when nothing better is known: the application's default.
    pub default_folder: Option<std::path::PathBuf>,
    pub fields: Vec<FileChooserField>,
    /// Texts the application shows beside its controls, read only.
    pub notes: Vec<String>,
    /// Ways to accept, offered in a menu beside the button (Windows' open drop-down):
    /// the answer chosen goes back as this choice's, the first one by default.
    pub accept_menu: Option<FileChooserChoice>,
    /// The choices and fields shown but not to be changed.
    pub disabled: Vec<String>,
}

/// What the user chose in a file chooser.
#[derive(Debug, Default, PartialEq)]
pub struct FileChooserAnswer {
    pub paths: Vec<std::path::PathBuf>,
    /// The type filter shown when the user chose, as a position in the request's.
    pub filter: Option<usize>,
    /// Each choice's id and the answer given.
    pub choices: Vec<(String, String)>,
}

/// An application's request, through the desktop portal, for files or folders to open,
/// or where to save.
#[derive(Debug)]
pub struct FileChooserRequest {
    pub purpose: FileChooserPurpose,
    /// The application's title for the window; empty when it gives none.
    pub title: String,
    /// The application's label for the button that accepts, mnemonics removed.
    pub accept_label: Option<String>,
    /// Several items may be chosen.
    pub multiple: bool,
    /// Folders are chosen instead of files, as when saving several files.
    pub directory: bool,
    /// The application's type filters, and the one shown first.
    pub filters: Vec<FileTypeFilter>,
    pub current_filter: Option<usize>,
    /// The folder the application suggests, known to be one; else the last one.
    pub current_folder: Option<std::path::PathBuf>,
    /// The extension a name saved without one takes, where applications leave that
    /// to the dialog (Windows): the shown filter's when it names one, else this one.
    pub default_extension: Option<String>,
    pub choices: Vec<FileChooserChoice>,
    pub extras: FileChooserExtras,
    /// The application's window, which the chooser opens over.
    pub parent: Option<FileChooserParent>,
    /// Receives the choice, or nothing when the user cancels.
    pub answer: futures::channel::oneshot::Sender<Option<FileChooserAnswer>>,
    /// Resolves when the application withdraws its request: the window closes unanswered.
    /// Also ends when the request is given up, which leaves the window unopened.
    pub withdrawn: futures::channel::oneshot::Receiver<()>,
    /// Told once the window is open; taken by the interface. A window that does not
    /// open in time leaves the request to the system's file chooser.
    pub shown: Option<futures::channel::oneshot::Sender<()>>,
}

/// An application's window, as the desktop portal names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChooserParent {
    /// An X11 window id.
    X11(u32),
    /// A toplevel the application exported through xdg-foreign.
    Wayland(String),
    /// A window handle.
    #[cfg(target_os = "windows")]
    Windows(isize),
}

/// What a taskbar entry shows of the running operations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TaskbarProgress {
    None,
    /// Operations still measuring what they will do.
    Indeterminate,
    /// The share done, from 0 to 1.
    Running(f32),
    /// Every running operation is paused.
    Paused(f32),
}

#[derive(Debug)]
pub struct InstanceMessage {
    pub request: InstanceRequest,
    /// The token the sender's launcher gave it, which lets the window come forward.
    pub activation_token: Option<String>,
}

/// Whether this process is the session's Oxyde.
pub enum InstanceClaim {
    /// The first one: requests from later launches and FileManager1 calls arrive here.
    First(futures::channel::mpsc::UnboundedReceiver<InstanceMessage>),
    /// Another Oxyde runs and received the locations: this process ends.
    Forwarded,
    /// Started for the file chooser portal after starts that failed before showing a
    /// window: this process shows none and only relays the portal's calls.
    Relay,
    /// No session bus, or no single instance on this system: this process stands alone.
    Alone,
}

/// `DriveInfo::drive_type` of a phone or camera, browsed at `mtp://<name>`.
pub const PORTABLE_DRIVE: &str = "portable";

/// Parent of the WSL distributions, which Explorer calls "Linux".
pub const WSL_ROOT: &str = r"\\wsl.localhost";
/// The only name of that root for the WSL built into Windows 10.
pub const WSL_LEGACY_ROOT: &str = r"\\wsl$";

/// The part of a WSL path after its root, under either name of the root.
pub fn wsl_relative(path: &str) -> Option<&str> {
    [WSL_ROOT, WSL_LEGACY_ROOT].into_iter().find_map(|root| {
        let rest = path.get(root.len()..)?;
        (path[..root.len()].eq_ignore_ascii_case(root)
            && rest.chars().next().is_none_or(|next| next == '\\'))
        .then_some(rest)
    })
}

pub fn is_wsl_path(path: &str) -> bool {
    wsl_relative(path).is_some()
}

/// What delivered the running Oxyde, which decides how a newer release reaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installation {
    /// Built from source, or placed by hand: releases are not checked.
    Unmanaged,
    /// Oxyde downloads, verifies and installs this entry of the update manifest itself.
    SelfUpdating {
        manifest_key: &'static str,
        signature: ReleaseSignature,
    },
    /// A system package: Oxyde announces releases and lets the user download this
    /// manifest entry, or the release page when there is none.
    Package { manifest_key: Option<&'static str> },
}

/// How a self-updating installation checks a release before installing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseSignature {
    /// The Tauri updater key, compiled into Oxyde: Windows.
    Minisign,
    /// Oxyde's package signing key, checked by `Platform::verify_openpgp`: Linux.
    OpenPgp,
}

/// Look of the minimize, maximize and close buttons drawn by Oxyde's own title bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowControlStyle {
    /// Full-height caption buttons with a red close hover.
    Windows,
    /// GNOME: round buttons on a translucent disc.
    Adwaita,
    /// KDE Plasma: bare glyphs, a disc only under the pointer.
    Breeze,
}

/// Abstraction des opérations spécifiques à l'OS.
/// Toute fonctionnalité native (lecteurs, ouverture, raccourcis, etc.)
/// doit passer par ce trait plutôt qu'appeler directement les API OS.
pub trait Platform: Send + Sync {
    /// Replace the window's file drop target. The callback runs on its UI thread.
    fn install_file_drop_target(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _callback: Box<dyn Fn(NativeFileDrop) -> FileDropEffect>,
    ) -> Result<(), String> {
        Err("Native file drops unavailable".into())
    }
    /// Blocking: what a native session offers besides `paths` (see `queue_file_drag`).
    fn read_file_drag_items(&self, _paths: &[String]) -> FileDragItems {
        FileDragItems::default()
    }
    /// Linux: serves what a receiver of a drag may ask of its source instead of reading
    /// the files: to write them into a folder, which `requested` gets. None without it.
    fn serve_drag_extraction(
        &self,
        _requested: Box<dyn Fn(String) + Send + Sync>,
    ) -> Option<DragExtraction> {
        None
    }
    /// Queue a native session after GPUI releases its App/Window borrows.
    fn queue_file_drag(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _paths: Vec<String>,
        _items: FileDragItems,
        _secondary: bool,
        _promised: Option<PromisedFiles>,
        _callback: Box<dyn FnMut(FileDragFeedback)>,
    ) -> Result<(), String> {
        Err("Native file dragging unavailable".into())
    }
    /// Includes foreign windows overlapping the owner's client rectangle.
    fn file_drag_pointer_outside(&self, _window: raw_window_handle::RawWindowHandle) -> bool {
        false
    }
    /// Deferred placement of a passive drag ghost; topmost only for a native session.
    /// `size` includes a transparent `inset` on each side, for the shadow: the visible ghost,
    /// not the window, keeps its distance from the cursor. With a `grip`, the pointer holds
    /// the visible ghost at that logical offset from its top left corner instead.
    fn place_drag_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _size: [f32; 2],
        _inset: f32,
        _scale: f32,
        _native: bool,
        _grip: Option<[f32; 2]>,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Cancel queued placements and hide this ghost permanently until destruction.
    fn dismiss_drag_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Puts `window` in front of the others without activating it.
    fn raise_window(&self, _window: raw_window_handle::RawWindowHandle) -> Result<(), String> {
        Ok(())
    }
    /// Cancel queued placements and hide this ghost until it is placed again.
    fn hide_drag_window(&self, _window: raw_window_handle::RawWindowHandle) -> Result<(), String> {
        Ok(())
    }
    /// Hands pages freed by a large release back to the system, where the allocator
    /// keeps them mapped. Call from a background thread.
    fn return_freed_memory(&self) {}
    /// Diagnostic scan of this process only. Call from a background thread.
    fn process_memory_snapshot(&self) -> Result<ProcessMemorySnapshot, String> {
        Err("Process memory diagnostics are unavailable on this platform".into())
    }
    /// Override the image zoom/pan cursor on the owning UI window.
    fn viewer_image_cursor(
        &self,
        _handle: raw_window_handle::RawWindowHandle,
        _zooming: bool,
        _dragging: bool,
    ) {
    }
    fn viewer_media_parent(&self, _handle: raw_window_handle::RawWindowHandle) -> Option<u64> {
        None
    }
    /// Place a nonactivating playback overlay in physical owner-client coordinates,
    /// stacked directly above the owner's video surface.
    fn place_viewer_overlay(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _owner: raw_window_handle::RawWindowHandle,
        _rect: [i32; 4],
        _visible: bool,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Hand overlays owned by the video surfaces of `owner` back to it.
    fn release_viewer_overlays(&self, _owner: raw_window_handle::RawWindowHandle) {}
    /// The pointer in physical client coordinates of a window, even outside it.
    fn cursor_client_position(
        &self,
        _handle: raw_window_handle::RawWindowHandle,
    ) -> Option<[i32; 2]> {
        None
    }
    /// Open the native window menu at the pointer, for a right click on a custom title bar.
    fn show_window_system_menu(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Show the file operations' progress on the window's taskbar entry, where the
    /// system has one. Call on the UI thread.
    fn set_taskbar_progress(
        &self,
        _window: raw_window_handle::RawWindowHandle,
        _progress: TaskbarProgress,
    ) {
    }

    #[doc(hidden)]
    fn run_viewer_media_worker(&self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Native media worker unavailable",
        ))
    }
    /// Background-only lookup. Extension includes its leading dot; no file is opened.
    fn file_kind_for_extension(
        &self,
        _extension: &str,
    ) -> Option<crate::models::file_entry::NativeFileKind> {
        None
    }

    /// The name to give an item in `folder` when its device refuses `name`.
    fn replacement_file_name(
        &self,
        _folder: &std::path::Path,
        _name: &std::ffi::OsStr,
    ) -> Option<std::ffi::OsString> {
        None
    }
    /// The name a transfer gives an item called `name` in `folder`, when its device or its
    /// volume refuses that one. Background only: it may try the volume.
    fn accepted_file_name(
        &self,
        folder: &std::path::Path,
        name: &std::ffi::OsStr,
    ) -> Option<std::ffi::OsString> {
        self.replacement_file_name(folder, name)
    }
    /// Name comparison of an existing directory; newly created children inherit it.
    fn file_name_rules(&self, directory: &std::fs::File) -> std::io::Result<FileNameRules>;
    /// Whether a rename in this folder can refuse, atomically, a name taken meanwhile.
    /// `false` where the file system is known to refuse it (batches then explain why).
    fn exclusive_rename(&self, _directory: &std::fs::File) -> bool {
        true
    }
    /// Background-only, scoped to one listing or search. Only metadata is queried.
    fn cloud_status_probe(&self, _directory: &std::path::Path) -> Option<CloudStatusProbe> {
        None
    }
    /// Background-only check after the directory itself reaches the requested availability.
    /// `None` means its contents could not be checked.
    fn cloud_folder_contents_ready(
        &self,
        _path: &std::path::Path,
        _availability: crate::models::CloudAvailability,
    ) -> Option<bool> {
        Some(true)
    }
    /// Commands enabled by the provider for the current item, queried off the UI thread.
    fn cloud_availability_commands(
        &self,
        _path: &str,
    ) -> Result<Vec<crate::models::CloudAvailability>, String> {
        Ok(Vec::new())
    }
    /// Runs the provider's native command on a background thread.
    fn set_cloud_availability(
        &self,
        _path: &str,
        _availability: crate::models::CloudAvailability,
    ) -> Result<(), String> {
        Err("Cloud availability commands are unavailable on this platform".into())
    }
    /// Cloud sync roots registered with the system for the current user.
    fn cloud_sync_roots(&self) -> Vec<crate::models::QuickAccessItem> {
        Vec::new()
    }
    /// Registered WSL distributions, read without starting any of them. Blocking.
    fn wsl_distributions(&self) -> Vec<crate::models::SidebarNode> {
        Vec::new()
    }
    /// Tells the user why Oxyde shows no window, without one of its own. Blocking, and off
    /// the interface thread once GPUI runs: Windows shows a message box.
    fn show_startup_error(&self, _title: &str, message: &str) {
        eprintln!("{message}");
    }
    /// Keeps GPUs the desktop does not render with asleep; returns what it disabled and
    /// why. Changes the process environment: call it while the process has a single thread.
    fn prefer_display_gpu(&self) -> Option<String> {
        None
    }
    /// Raises the open file limit where it is too low for large copies; returns what it
    /// did, for the log. Before the first thread.
    fn raise_open_file_limit(&self) -> Option<String> {
        None
    }
    /// Locations the desktop asked this launch to open, instead of the saved tabs.
    fn startup_locations(&self) -> Vec<String> {
        Vec::new()
    }
    /// Becomes the session's Oxyde, or hands `locations` to the one already running.
    /// Runs before the first window, which the forwarding process never opens.
    fn claim_instance(&self, _locations: &[String]) -> InstanceClaim {
        InstanceClaim::Alone
    }
    /// Names the process for the taskbar, so that its button is the one of its
    /// shortcuts. Before the first window.
    fn identify_process(&self) {}
    /// Gives a main window the process identity, and this program, with no argument, as
    /// what its taskbar button starts and pins.
    fn identify_main_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Lists `menu` under Oxyde's taskbar button. Blocking.
    fn set_taskbar_menu(&self, _menu: &TaskbarMenu) {}
    /// Lists Oxyde under `label` in the menus of the system's folders where this copy
    /// should be, and removes it where it should not. Blocking.
    fn refresh_folder_menus(&self, _label: &str) {}
    /// Removes Oxyde from the menus of the system's folders, before it is uninstalled.
    fn withdraw_from_folder_menus(&self) {}
    /// Stops taking later launches, as the application starts to quit: one handed over
    /// from then on would never be shown. Returns at once.
    fn release_instance(&self) {}
    /// Whether this process was started to choose files for an application, by the
    /// session bus for the desktop portal or by the launcher of a Windows dialog: it
    /// opens no main window until a later launch asks for one.
    fn started_for_file_chooser(&self) -> bool {
        false
    }
    /// Whether an application still waits for a file chosen through Oxyde, which keeps
    /// Oxyde running after its last window.
    fn answering_file_chooser(&self) -> bool {
        false
    }
    /// Gives the foreground to the window a file chooser answered, as the chooser is
    /// about to close, when Oxyde has it. UI thread.
    fn return_foreground(&self, _parent: &FileChooserParent) {}
    /// The interface thread is panicking: applications waiting for a file from Oxyde get
    /// the system's file chooser instead. Blocks until they are answered.
    fn hand_off_file_choosers(&self) {}
    /// Hands the desktop portal's calls to the system's file chooser, without a window,
    /// until none came for a while. Blocking.
    fn relay_file_chooser(&self) {}
    /// How releases reach this copy of Oxyde. Cheap: the About page asks at each render.
    fn installation(&self) -> Installation {
        Installation::Unmanaged
    }
    /// Window buttons that match the running desktop.
    fn window_control_style(&self) -> WindowControlStyle {
        WindowControlStyle::Windows
    }
    /// Whether the system asks applications for a dark interface, `None` when it does not
    /// say. Blocking, for the first window's colors; GPUI reports the changes that follow.
    fn prefers_dark(&self) -> Option<bool> {
        None
    }
    /// HTTPS GET into memory, bounded by `limit` bytes.
    fn download(&self, _url: &str, _limit: usize) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
    /// Check `signature`, an armored detached OpenPGP signature, of `data` against
    /// Oxyde's package signing key.
    fn verify_openpgp(&self, _data: &std::path::Path, _signature: &[u8]) -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
    /// Install the verified release and arrange for Oxyde to start again once this
    /// process has exited: Windows runs its Setup, which waits; Linux installs at once.
    fn launch_update(&self, _setup: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
    #[doc(hidden)]
    fn check_broker_pressure(&self) -> std::io::Result<()> {
        Ok(())
    }
    /// Temporary folder for private staging, on a volume that keeps access
    /// rights and file identities.
    fn protected_temporary_dir(&self) -> std::io::Result<std::path::PathBuf> {
        crate::app_paths::temporary_dir()
    }
    #[doc(hidden)]
    fn cache_proof_key(&self, _path: &std::path::Path) -> std::io::Result<[u8; 32]> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Persistent cache keys unavailable",
        ))
    }
    #[doc(hidden)]
    fn seal_cache_proof(
        &self,
        _bytes: &[u8],
        _key: &[u8; 32],
        _protect: bool,
    ) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Persistent cache proofs unavailable",
        ))
    }
    /// Attempt to interrupt synchronous broker I/O on cancellation/deadline, whose time does
    /// not run during any of `pauses`.
    /// Drivers may refuse cancellation; this is not an unconditional deadline.
    #[doc(hidden)]
    fn watch_broker_io(
        &self,
        _remaining: std::time::Duration,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        _pauses: Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> std::io::Result<IoCancellationGuard> {
        Ok(IoCancellationGuard::new(()))
    }
    /// Lets helper threads of the calling one run their I/O under the scopes it is in.
    #[doc(hidden)]
    fn share_broker_io(&self) -> SharedBrokerIo {
        SharedBrokerIo::new(|| Ok(IoCancellationGuard::new(())))
    }
    /// Keep cleanup I/O on this thread from being interrupted by an enclosing
    /// broker scope that is already stopping.
    #[doc(hidden)]
    fn suspend_broker_io_cancellation(&self) -> IoCancellationGuard {
        IoCancellationGuard::new(())
    }
    #[doc(hidden)]
    fn retain_archive_source(
        &self,
        path: &std::path::Path,
    ) -> std::io::Result<RetainedArchiveSource> {
        let _cancellation = self.watch_broker_io(
            std::time::Duration::from_secs(15),
            Default::default(),
            Default::default(),
        )?;
        let parents = crate::systems::path_parents::HeldParents::new(path)?;
        let file = self.open_archive_source(&parents.resolved_path(path)?, false)?;
        Ok(RetainedArchiveSource {
            file,
            _parents: parents,
        })
    }
    /// `waited`: the user waits for this one before anything else, such as a file to open. It
    /// has a slot of its own, which an operation that can be paused must never hold.
    #[cfg(feature = "archive-workers")]
    fn run_archive_io_worker(
        &self,
        operation: crate::utils::archive_io_protocol::Operation,
        waited: bool,
        controls: &dyn Fn() -> std::io::Result<crate::utils::archive_io_protocol::Control>,
        handler: &mut dyn FnMut(
            crate::utils::archive_io_protocol::Frame,
        )
            -> std::io::Result<crate::utils::archive_io_protocol::Frame>,
    ) -> std::io::Result<std::time::Duration>;
    /// Lists one folder of an archive, with the index it was read from if `with_index`
    /// and it fits; `checkpoint` stops the wait and the worker once the listing is no
    /// longer wanted.
    #[cfg(feature = "archive-workers")]
    fn list_archive_directory(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        internal: &str,
        with_index: bool,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<
        oxyde_archive_protocol::utils::archive_listing_protocol::Listed,
        crate::models::CommandError,
    >;
    /// Every entry of an archive. One index is read at a time: `patience` bounds the wait
    /// for the one under way, a long search perhaps, before giving up with an error.
    #[cfg(feature = "archive-workers")]
    fn index_archive_contents(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        patience: Option<std::time::Duration>,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError>;
    /// Checks the password remembered for an encrypted archive in a confined worker;
    /// `patience` bounds the wait for a listing under way, and `checkpoint` stops the wait and
    /// the worker. It must not wait itself: a listing waits for the slot.
    #[cfg(feature = "archive-workers")]
    fn verify_archive_password(
        &self,
        path: &std::path::Path,
        secret: Option<&oxyde_archive_protocol::utils::archive_password::ArchiveSecret>,
        patience: Option<std::time::Duration>,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> Result<(), crate::models::CommandError>;
    fn initialize_preview_worker(&self) -> std::io::Result<()> {
        Ok(())
    }

    /// Windows executes bounded preview parsing in a hidden resource-limited process.
    fn run_preview_worker(&self, _mode: &str, _path: &std::path::Path) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Preview worker unavailable on this platform",
        ))
    }
    /// Snapshot mode denies source writes and replacement on Windows. Tracking
    /// mode keeps the identity alive while permitting subsequent external edits.
    fn open_archive_source(
        &self,
        path: &std::path::Path,
        allow_changes: bool,
    ) -> std::io::Result<std::fs::File>;
    fn file_identity(&self, file: &std::fs::File) -> std::io::Result<FileIdentity>;
    /// Whether `path` still leads to `file`, a copy held since its publication there. On a
    /// local Windows volume, that handle and those of its folders fix their names.
    fn leads_to(&self, path: &std::path::Path, file: &std::fs::File) -> std::io::Result<bool>;
    /// The last change of anything in `file`, its dates included. None where the file system
    /// has no reliable change time, or on a server.
    fn file_changed(&self, _file: &std::fs::File) -> std::io::Result<Option<FileChange>> {
        Ok(None)
    }
    fn retained_file_path(
        &self,
        file: &std::fs::File,
        fallback: &std::path::Path,
    ) -> std::io::Result<std::path::PathBuf>;
    /// `std::fs::canonicalize`; Windows also resolves volumes the mount manager does not know.
    fn canonical_path(&self, path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        std::fs::canonicalize(path)
    }
    fn system_executable(
        &self,
        executable: SystemExecutable,
    ) -> std::io::Result<std::path::PathBuf>;
    /// Holds an ordinary directory without following a reparse point. On Windows
    /// the handle denies deletion/renaming until it is dropped.
    fn hold_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// On Windows deny parent renames. Existing reparse directories also deny
    /// data writers, but attribute-only reparse mutation remains possible.
    /// Ordinary directories allow write sharing for native child renames.
    fn hold_operation_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// Open a resolved ordinary parent, rejecting reparse traversal atomically on Windows.
    fn hold_resolved_operation_directory(
        &self,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Whether no name leading to `directory` can change while `held` stays held: `held`
    /// holds the folders of a requested path then those of its resolved path, each from the
    /// root down, and both are the same local folders, reached without any link. Decided
    /// from the handles; any doubt answers no. Linux never freezes names.
    fn held_names_are_fixed(
        &self,
        _held: &[std::sync::Arc<crate::systems::kept_handles::KeptFile>],
        _directory: &std::fs::File,
        _resolved: &std::path::Path,
    ) -> bool {
        false
    }
    /// Ensure one ordinary child relative to the held parent on Windows. The
    /// boolean reports whether this native call created it, without an exists race.
    fn ensure_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, bool)>;
    /// Track an ordinary source directory by identity, allowing subsequent child moves.
    fn track_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Exclusively create a journal directory, retaining metadata access without
    /// blocking child moves. Windows resolves only the child of the held parent.
    fn create_journal_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        hidden: bool,
    ) -> std::io::Result<std::fs::File>;
    /// Restore readonly/hidden on the created object, rather than resolving its name.
    fn restore_journal_directory(
        &self,
        directory: &std::fs::File,
        path: &std::path::Path,
        permissions: std::fs::Permissions,
        hidden: bool,
    ) -> std::io::Result<()>;
    /// On Windows reopen one child without reparse traversal, verify the retained
    /// identity, and delete by handle only if the kernel finds it empty.
    fn remove_empty_operation_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        expected: FileIdentity,
    ) -> std::io::Result<()>;
    /// Open the basename relative to the retained parent, without following reparse objects.
    fn open_operation_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        read_contents: bool,
    ) -> std::io::Result<std::fs::File>;
    /// Inspect one child of a bound source parent without following its final link.
    fn track_source_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Whether this child is removed, its name staying until the last program that holds it lets
    /// it go, as on Windows.
    fn awaits_removal(&self, _parent: &std::fs::File, _path: &std::path::Path) -> bool {
        false
    }
    /// Whether another volume or a folder from elsewhere is mounted at `item`, found in
    /// `parent`: what it shows is not in that folder.
    fn is_mounted(&self, parent: &std::fs::File, item: &std::fs::File) -> std::io::Result<bool>;
    /// Read/list an ordinary source directory, preventing its rename on Windows.
    fn open_source_directory(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Read-only snapshot of a bound source; Copy does not require DELETE access.
    fn open_copy_source(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Enumerate the opened directory itself. Each invocation starts at its beginning.
    fn enumerate_source_directory(
        &self,
        directory: &std::fs::File,
        visitor: &mut dyn FnMut(std::ffi::OsString) -> std::io::Result<()>,
    ) -> std::io::Result<()>;
    /// The captured link, when transfers copy it as a link. `None` for any other item,
    /// and for the reparse points Windows gives another meaning, which stay refused.
    fn source_link_target(
        &self,
        _captured: &std::fs::File,
        _metadata: &std::fs::Metadata,
    ) -> Option<std::io::Result<LinkTarget>> {
        None
    }
    /// Whether an open file holds content of its own: a link, a socket or a device does not.
    /// On Windows, a deduplicated file or one kept elsewhere does, given by its driver.
    fn is_ordinary_file(&self, _file: &std::fs::File, metadata: &std::fs::Metadata) -> bool {
        metadata.is_file()
    }
    /// Create a link in the held parent and return the link itself. `replace` swaps it
    /// in over an existing file or link in one rename. Fails with `LINKS_NOT_HELD` or
    /// `LINK_RIGHT_MISSING` where the volume or the system allows none.
    fn create_link(
        &self,
        _parent: &std::fs::File,
        _path: &std::path::Path,
        _target: &LinkTarget,
        _replace: bool,
    ) -> std::io::Result<std::fs::File> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Whether `path` is, or lies in, what a trash holds: a change there would be made
    /// behind the back of its records.
    fn in_trash(&self, _path: &std::path::Path) -> bool {
        false
    }
    /// What a link to `target` holds, as the file manager of the system makes one: a symbolic
    /// link naming its path (Linux), a shortcut (Windows). A link gets one to itself. Blocking.
    fn new_link_content(&self, _target: &std::path::Path) -> std::io::Result<NewLinkContent> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// A link to `target`, relative and with `/` between names. `directory`: it leads to a
    /// folder, which Windows records.
    fn relative_link(&self, target: &str, _directory: bool) -> LinkTarget {
        LinkTarget::new(target.as_bytes().to_vec(), 0)
    }
    /// Give `file`, found at `source` in its held parent, one more name on its volume, never
    /// replacing anything. Fails with `Unsupported` where files have a single name, or when
    /// this one has as many as it may.
    fn create_hard_link(
        &self,
        file: &std::fs::File,
        source_parent: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Give a file or a folder just created the permissions `mode`. Nothing on Windows.
    fn set_created_mode(&self, _item: &std::fs::File, _mode: u32) -> std::io::Result<()> {
        Ok(())
    }
    /// Gives `rewritten`, about to take the place of `original`, what writing in place would
    /// have kept: its permissions and other attributes, as far as the user may. Linux fails
    /// where it would stay open to more accounts than `original`. Windows never does: where
    /// its rights cannot be written, on some shares, a file has those of its folder.
    fn keep_attributes(
        &self,
        original: &std::fs::File,
        rewritten: &std::fs::File,
    ) -> std::io::Result<()>;
    /// Move a link itself between held parents of one volume and return it;
    /// another volume fails with `CrossesDevices`.
    fn rename_link(
        &self,
        _source_parent: &std::fs::File,
        _source: &std::path::Path,
        _parent: &std::fs::File,
        _destination: &std::path::Path,
        _replace: bool,
    ) -> std::io::Result<std::fs::File> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Remove a link of the held parent once `verify` accepts that exact link.
    fn remove_link(
        &self,
        _parent: &std::fs::File,
        _path: &std::path::Path,
        _verify: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Hold a rename source, including directories and the reparse entry itself.
    /// Windows prevents replacement after opening and resolves only the held parent's child.
    fn open_rename_item(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Rename into a held directory without replacing an existing destination.
    fn rename_operation_item(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        source_parent: &std::fs::File,
        parent: &std::fs::File,
        destination: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Batch publication must never fall back to a check followed by a replacing rename.
    fn rename_batch_item(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
    ) -> std::io::Result<()> {
        self.rename_operation_item(file, source, parent, parent, destination)
    }
    /// The item just renamed to `destination`, opened again where its new name may have made
    /// another object of it: the handle that renamed it then no longer identifies it.
    fn reopened_item(
        &self,
        _parent: &std::fs::File,
        _destination: &std::path::Path,
    ) -> Option<std::fs::File> {
        None
    }
    /// Hold a copied output for verification/publication and attribute-safe cleanup on Windows.
    fn open_copied_file(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Hold a written output for its verification: reading only, without the delete
    /// or attribute access a drop folder refuses. Windows shares reading only.
    fn open_copied_output(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File> {
        self.open_copied_file(parent, path)
    }
    /// Whether a copy's verification may read through `writer`, the creation handle
    /// `copy_file_with_progress` passed to its observer, by position. Windows: the
    /// handle CopyFileEx opens reads and shares nothing, and reopening a file just
    /// written waits for the antivirus scan.
    fn copy_writer_verifies(&self, _writer: &std::fs::File) -> bool {
        false
    }
    /// Whether a copy's output may be read through `writer`, by position, while the native
    /// copy still writes it.
    fn output_reads_while_written(&self, writer: &std::fs::File) -> bool {
        self.copy_writer_verifies(writer)
    }
    /// The content of `file` in a temporary one of this computer, where its device gives a
    /// whole file faster than its parts.
    fn bring_whole(&self, _file: &std::fs::File) -> Option<std::fs::File> {
        None
    }
    /// Whether the volume holding `file` is served over the network.
    fn on_network(&self, _file: &std::fs::File) -> bool {
        false
    }
    /// Whether the volume holding `folder` may show others as its own folders, which go once
    /// disconnected, as GVfs does of shares and phones.
    fn shows_many_volumes(&self, _folder: &std::fs::File) -> bool {
        false
    }
    /// Whether a program may be writing to `file` right now. False where the system does
    /// not tell: its change time then does.
    fn open_for_writing(&self, _file: &std::fs::File) -> bool {
        false
    }
    /// Hands what was written to `file` to its device, so that a write the system
    /// deferred and could not finish is reported here, without waiting for the device's
    /// own cache as `sync_all` does: the file may not survive a power cut. For private
    /// files nobody reads after a restart. Linux leaves them to the page cache.
    fn write_back_private_file(&self, _file: &std::fs::File) -> std::io::Result<()> {
        Ok(())
    }
    /// Reads a copy's output at `offset`, without its cursor. Windows waits on an
    /// event of its own: the creation handle is asynchronous, and the native copy
    /// may still be using it.
    fn read_output_at(
        &self,
        file: &std::fs::File,
        buffer: &mut [u8],
        offset: u64,
    ) -> std::io::Result<usize> {
        #[cfg(unix)]
        {
            std::os::unix::fs::FileExt::read_at(file, buffer, offset)
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::FileExt::seek_read(file, buffer, offset)
        }
    }
    /// Confirm that `file`, just created as `path` in the held `parent`, lies in it.
    /// Windows creates copies by path, which an empty parent turned junction since
    /// would redirect; Linux creates relative to the held parent.
    fn verify_created_child(
        &self,
        _parent: &std::fs::File,
        _file: &std::fs::File,
        _path: &std::path::Path,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// Delete the held copy, read-only or not.
    fn remove_copied_file(
        &self,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Rename by source identity into the retained destination parent on Windows.
    fn rename_operation_file(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        parent: &std::fs::File,
        destination: &std::path::Path,
        replace: bool,
    ) -> std::io::Result<()>;
    /// Remove the selected object and its children by retained identities.
    /// Reparse entries and links are removed themselves; their targets are never traversed.
    /// `workers` above one removes independent subfolders in parallel;
    /// both callbacks are then called from several threads.
    /// A folder loses all it can: `refused` is told the items that stay, but not the
    /// folders that stay because they hold them.
    fn remove_operation_tree(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
        workers: usize,
        checkpoint: &(dyn Fn() -> std::io::Result<()> + Sync),
        refused: RefusedRemoval,
    ) -> std::io::Result<()>;
    /// Whether Turbo removes several items of the folder of `path` faster at once
    /// than one after the other.
    fn parallel_deletion(&self, _path: &std::path::Path) -> bool {
        true
    }
    /// Exclusively create hidden staging (Undo's set-aside folders) and a retained non-deletable marker on Windows.
    fn create_copy_staging(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<(std::fs::File, std::fs::File)>;
    /// Exclusively create an operation output relative to its held parent; retain
    /// rename/delete access and exclude external writers/replacement on Windows.
    fn create_operation_output(
        &self,
        parent: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<std::fs::File>;
    /// Reopen a staging folder an ended process left, as `create_copy_staging` holds
    /// it, so `remove_copy_staging` can remove it; a link or reparse point is refused.
    fn open_copy_staging(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// Remove only the staging marker and empty directory. Output cleanup needs a separately retained ownership proof.
    fn remove_copy_staging(
        &self,
        directory: &std::fs::File,
        pin: std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()>;
    fn lock_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    fn read_cache_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// Publish an optional preview cache. Windows retains ordinary parents and
    /// the exclusively created file through write, rename and error cleanup.
    fn write_preview_cache(
        &self,
        path: &std::path::Path,
        temporary: &std::path::Path,
        write: &mut dyn FnMut(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<()>;
    /// Open a cache entry for eviction: refused while another reader holds it open.
    fn open_cache_cleanup(
        &self,
        path: &std::path::Path,
        directory: bool,
    ) -> std::io::Result<std::fs::File>;
    /// Confirm, just before deletion, that no reader opened an entry since its cleanup
    /// handle was obtained. Windows sharing already refuses such openers.
    fn confirm_cache_cleanup(&self, _file: &std::fs::File) -> std::io::Result<()> {
        Ok(())
    }
    fn ensure_archive_directory(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    fn create_archive_file(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// Read/write bounded native Internet provenance; unsupported platforms use None.
    fn read_file_provenance(&self, path: &std::path::Path) -> std::io::Result<Option<Vec<u8>>>;
    fn write_file_provenance(&self, path: &std::path::Path, data: &[u8]) -> std::io::Result<()>;
    /// Mark the exclusively created output relative to its retained parent.
    fn write_archive_output_provenance(
        &self,
        parent: &std::fs::File,
        file: &std::fs::File,
        path: &std::path::Path,
        data: &[u8],
    ) -> std::io::Result<()>;
    fn read_archive_output_provenance(
        &self,
        parent: &std::fs::File,
        file: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<Option<Vec<u8>>>;
    /// Put back a copy's access date after Oxyde read it for verification: FUSE file
    /// systems such as ntfs-3g update it despite `O_NOATIME`. Windows keeps its own.
    fn restore_access_date(
        &self,
        _file: &std::fs::File,
        _accessed: std::time::SystemTime,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// Whether one rename can be expected to move an item from the first folder into
    /// the second.
    fn same_mount(&self, _first: &std::fs::File, _second: &std::fs::File) -> std::io::Result<bool> {
        Ok(false)
    }
    /// Extended attributes and ACLs a copy keeps from this source. None on Windows,
    /// whose native copy keeps its own.
    fn extended_attributes(&self, _file: &std::fs::File) -> std::io::Result<ExtendedAttributes> {
        Ok(ExtendedAttributes::default())
    }
    /// Give a directory created by a copy the attributes of its source, once its
    /// content is in place. Its owner keeps full access. No date on Windows, as Explorer.
    fn restore_directory_attributes(
        &self,
        _directory: &std::fs::File,
        _source: &DirectoryAttributes,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// Blocking copy with native metadata/streams where supported. The callback
    /// Reports main-stream bytes; only an absent destination is accepted.
    /// A supplied source handle must already hold the same source path/identity, and
    /// its caller the folders leading to it.
    /// The destination parent handle must retain the same directory as the path.
    /// The creation observer receives the actual output before progress callbacks.
    /// It may duplicate that handle for ownership tracking.
    /// The progress callback may wait for pause or return an error to stop.
    fn copy_file_with_progress(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
        held_source: Option<&std::fs::File>,
        destination_parent: &std::fs::File,
        created: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
        progress: &mut dyn FnMut(u64) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.copy_file_observed(
            source,
            destination,
            held_source,
            destination_parent,
            created,
            &mut |_, _, _| {},
            progress,
        )
        .map(|_| ())
    }
    /// `copy_file_with_progress`, also telling `written`, with the creation handle,
    /// how many bytes of the main stream are written and its size, after each part:
    /// those bytes may be read back, and the last call, before the final flush,
    /// reports the whole stream. Never called when the copy shares the source's blocks.
    #[allow(clippy::too_many_arguments)]
    fn copy_file_observed(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
        held_source: Option<&std::fs::File>,
        destination_parent: &std::fs::File,
        created: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
        written: &mut dyn FnMut(&std::fs::File, u64, u64),
        progress: &mut dyn FnMut(u64) -> std::io::Result<()>,
    ) -> std::io::Result<Transferred>;
    /// Opens a regular file for a history move, keeping its identity stable.
    fn open_file_for_move(&self, path: &std::path::Path) -> std::io::Result<std::fs::File>;
    /// Renames the opened file without replacing an existing destination.
    fn rename_open_file_exclusive(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Publishes a completed copy over an explicitly accepted existing target.
    fn replace_open_file(
        &self,
        file: &std::fs::File,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Makes the copies that deferred their own flush durable on the volume holding
    /// `file`, the last of them, through the handle that wrote it. Linux writes every
    /// pending change of the volume; Windows copies did, and miss the device's cache.
    fn sync_volume(&self, _file: &std::fs::File) -> std::io::Result<()> {
        Ok(())
    }
    /// Whether a new file or folder flushed by itself, then the folders that name it, is
    /// found again after a power cut, without flushing the rest of its volume.
    fn flushes_alone(&self, _file: &std::fs::File) -> bool {
        false
    }
    /// Whether the name `file` just took over another one reaches the device with the flush
    /// of its volume, asked through it or a later file. Otherwise it owes its `sync_name`.
    fn flushes_names_together(&self, _file: &std::fs::File) -> bool {
        true
    }
    /// Makes the new name of `file`, in the held `parent`, durable by itself.
    fn sync_name(&self, file: &std::fs::File, _parent: &std::fs::File) -> std::io::Result<()> {
        file.sync_all()
    }
    /// Removes the opened source after a verified copy has been published.
    fn remove_open_file(&self, file: &std::fs::File, path: &std::path::Path)
        -> std::io::Result<()>;
    /// Makes sure that the name of an object just removed, all its handles closed, is free in
    /// the held `parent`: some servers refuse without telling. A failure does not prove that
    /// the object is still there.
    fn confirm_removal(
        &self,
        _parent: &std::fs::File,
        _path: &std::path::Path,
        _removed: FileIdentity,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// Remove an opened ordinary directory only when the kernel finds it empty.
    /// Windows deletes that held object, without a path reopen or recursive removal.
    fn remove_open_empty_directory(
        &self,
        directory: &std::fs::File,
        path: &std::path::Path,
    ) -> std::io::Result<()>;
    /// Blocking native trash operations; callers must run them on a worker.
    fn list_trash_items(&self) -> Result<Vec<trash::TrashItem>, String>;
    /// Optional optimized display listing; never used as authority for mutations.
    fn list_trash_entries(&self) -> Result<Option<Vec<crate::models::TrashEntry>>, String> {
        Ok(None)
    }
    /// None means this target needs the caller's complete listing.
    fn stream_trash_entries(
        &self,
        _emit: &mut dyn FnMut(Vec<crate::models::TrashEntry>) -> bool,
    ) -> Option<Result<(), String>> {
        None
    }
    /// An error about `TrashRestoreIssue::Rights` comes with the items back.
    fn restore_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String>;
    #[cfg(target_os = "windows")]
    fn restore_trash_history(
        &self,
        items: Vec<trash::TrashItem>,
        journal: &[crate::models::transaction::HistoryDeletedItem],
    ) -> Result<(), String>;
    /// Puts back one item whose folder is closed to the user.
    #[cfg(target_os = "windows")]
    fn restore_trash_item_with(
        &self,
        item: &trash::TrashItem,
        side: &dyn Administrator,
    ) -> Result<(), String>;
    /// As `restore_trash_history`, `side` moving back what `closed` tells the user may not.
    #[cfg(target_os = "windows")]
    fn restore_trash_history_with(
        &self,
        items: Vec<trash::TrashItem>,
        journal: &[crate::models::transaction::HistoryDeletedItem],
        side: &dyn Administrator,
        closed: &dyn Fn(ProtectedChange<'_>) -> bool,
    ) -> Result<(), String>;
    fn purge_trash_items(&self, items: Vec<trash::TrashItem>) -> Result<(), String>;
    /// Empties every Recycle Bin. Elsewhere, the items the user agreed to are purged.
    #[cfg(target_os = "windows")]
    fn empty_trash(&self) -> Result<(), String>;
    /// Prevent recursive sidebar expansion into OS-managed branches.
    fn bulk_expand_excluded(&self, path: &str, name: &str) -> bool;
    /// Whether the system or the installed applications fill the folder at `path`. Only that
    /// folder itself: one inside it is not told apart from any other. Reads no disk.
    fn is_managed_folder(&self, path: &std::path::Path) -> bool;

    #[cfg(target_os = "windows")]
    fn recycle_bin_usage(&self) -> Result<(u64, u64), String>;
    /// The size of the content of `items`, and how many of them have one.
    #[cfg(not(target_os = "windows"))]
    fn trash_usage(&self, items: &[trash::TrashItem]) -> (u64, u64);
    fn recycle_bin_config(
        &self,
        path: String,
    ) -> Result<crate::commands::ops::TrashSystemConfig, String>;
    fn set_recycle_bin_config(
        &self,
        config: crate::commands::ops::TrashSystemConfig,
    ) -> Result<(), String>;
    /// Read the original path from native trash metadata when the Shell name is opaque.
    fn trash_original_path(&self, id: &std::path::Path) -> Option<std::path::PathBuf>;

    /// Recognizes actual trash entries; ordinary file paths are omitted.
    fn trash_transfer_entries(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<TrashTransferEntry>, String>;
    /// Has `item`, renamed out of the trash into the folder of `parents`, take the rights that
    /// folder gives, in place of those of the trash. Nothing to do where the trash gives none.
    fn inherit_rights(
        &self,
        _item: std::fs::File,
        _parents: &crate::systems::path_parents::HeldParents,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// Retain metadata for Undo only when the entire payload has left the trash.
    fn detach_trash_metadata(
        &self,
        entry: &TrashTransferEntry,
    ) -> Result<Option<DetachedTrashMetadata>, String>;
    /// Freedesktop content of a listed item; its `id` names the `.trashinfo` record.
    #[cfg(not(target_os = "windows"))]
    fn trash_content_path(&self, item: &trash::TrashItem) -> Option<std::path::PathBuf>;
    /// Automatic trash cleanup owned by the desktop (GNOME or KDE); blocking.
    #[cfg(not(target_os = "windows"))]
    fn trash_retention(&self) -> Result<TrashRetention, String>;
    #[cfg(not(target_os = "windows"))]
    fn set_trash_retention(&self, retention: &TrashRetention) -> Result<(), String>;

    /// Last native cleanup, called only after application cleanup and runtime shutdown,
    /// just before the process exits.
    fn finish_process_shutdown(&self) -> Result<(), String>;

    /// Resolve a cache source without I/O; identify directories and preserve special entries.
    fn file_icon_source(&self, path: &str, is_dir: bool, preserve_path: bool) -> String;
    #[cfg(target_os = "windows")]
    fn pause_icon_cache_writes(&self) -> Box<dyn std::any::Any>;
    #[cfg(target_os = "windows")]
    fn purge_icon_cache(&self);
    #[cfg(target_os = "windows")]
    fn set_clipboard_text(&self, text: String) -> Result<(), crate::models::CommandError>;

    /// Current user's regional formatting locale.
    fn regional_locale(&self) -> Option<String>;
    /// Identifies native time-zone settings, including daylight-saving rules.
    fn calendar_timezone_signature(&self) -> Option<String>;
    /// Current user's interface language, independent of regional date formats.
    fn interface_locale(&self) -> Option<String>;

    /// Returns hidden, system, and reparse point flags for a directory entry.
    fn file_attributes(&self, metadata: &std::fs::Metadata, name: &str) -> (bool, bool, bool);

    /// `file_attributes` where the name alone decides them: a walk then reads the metadata
    /// only of the entries it needs. `None` where the metadata counts.
    fn file_attributes_from_name(&self, _name: &str) -> Option<(bool, bool, bool)> {
        None
    }

    /// Names a directory hides through its own list (`.hidden` on Linux, as GIO and Nautilus read it).
    fn listed_hidden_names(
        &self,
        _directory: &std::path::Path,
    ) -> std::collections::HashSet<String> {
        std::collections::HashSet::new()
    }

    /// Whether the file system exposes a System attribute distinct from Hidden.
    fn has_system_file_attribute(&self) -> bool {
        false
    }

    /// Applies an absolute scheduling priority to the current worker thread.
    /// Callers go through `apply_thread_priority`, which tracks the applied state.
    fn set_thread_priority(&self, priority: ThreadPriority);

    /// Deletes files permanently or sends them to the system trash.
    fn shell_delete(&self, paths: &[std::path::PathBuf], recycle: bool) -> Result<(), String>;

    /// Windows obtains an item-level receipt, checking a known identity at dispatch.
    fn shell_delete_tracked(
        &self,
        path: &std::path::Path,
        _proof: Option<crate::models::transaction::HistoryFileIdentity>,
    ) -> ShellDeleteOutcome {
        ShellDeleteOutcome::from_result(self.shell_delete(&[path.to_path_buf()], true))
    }
    #[cfg(target_os = "windows")]
    fn shell_delete_tracked_controlled(
        &self,
        path: &std::path::Path,
        proof: Option<crate::models::transaction::HistoryFileIdentity>,
        _control: ShellDeleteControl,
    ) -> ShellDeleteOutcome {
        self.shell_delete_tracked(path, proof)
    }
    #[cfg(target_os = "windows")]
    fn shell_delete_files_tracked(
        &self,
        files: &[(
            std::path::PathBuf,
            crate::models::transaction::HistoryFileIdentity,
        )],
        control: ShellDeleteControl,
    ) -> Vec<ShellDeleteOutcome> {
        files
            .iter()
            .map(|(path, proof)| {
                self.shell_delete_tracked_controlled(path, Some(*proof), control.clone())
            })
            .collect()
    }

    /// Lists entries in the operating system's network neighborhood.
    fn list_network_vicinity(&self) -> Result<Vec<crate::models::FileEntry>, String>;
    /// Shares of a `\\server`, or on Linux the entries of a remote URI that `connect_remote` browses.
    fn list_network_shares(&self, server: &str) -> Result<Vec<crate::models::FileEntry>, String>;
    /// Drops a server from the recent servers the network list shows.
    fn forget_recent_server(&self, _uri: &str) {}
    /// Locations that `connect_remote` opens, such as `smb://server/share` on Linux, or
    /// those of `is_portable_path`, which need no connection.
    fn is_remote_uri(&self, _text: &str) -> bool {
        false
    }
    /// Whether `path` lies on a phone or camera without a drive letter, as
    /// `mtp://Pixel 7/DCIM` (Windows): no file function reads it, `list_portable` and
    /// `portable_session` do.
    fn is_portable_path(&self, _path: &str) -> bool {
        false
    }
    /// Whether `path` lies on a device that may convert its photos and videos while it gives
    /// them: an iPhone, until its photos show that it gives the originals. Blocking on Windows.
    fn converts_media(&self, _path: &std::path::Path) -> bool {
        false
    }
    /// The folder under which a phone or a camera shows its files, when `path` is there: gone
    /// once the device is. None for `is_portable_path`.
    fn device_root(&self, _path: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
    /// A file that goes as soon as the device holding `path` is unplugged, unlike
    /// `device_root`, which can stay a little longer. None when it is not found.
    fn device_node(&self, _path: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
    /// Shows again under `device_root` the files of the device that held `path`, plugged in
    /// again since. Whether it did. Blocking, for seconds.
    fn reach_device(&self, _path: &std::path::Path) -> bool {
        false
    }
    /// Whether the files of the device holding `path` are read whole when they are opened,
    /// while the device answers nothing else.
    fn gives_files_whole(&self, _path: &std::path::Path) -> bool {
        false
    }
    /// The entries of a folder for which `is_portable_path`, for the interface. Setting
    /// `cancel` gives up. Blocking, for seconds on a large folder.
    fn list_portable(
        &self,
        path: &str,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Vec<crate::models::FileEntry>, crate::models::CommandError> {
        Err(crate::models::CommandError::PathNotFound(path.to_owned()))
    }
    /// The entry of a file for which `is_portable_path`, as its folder was last listed.
    fn portable_entry(&self, _path: &str) -> std::io::Result<crate::models::FileEntry> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// What a file for which `is_portable_path` holds, for the interface, piece by piece,
    /// refused past `limit` bytes. Setting `cancel` gives up. Blocking, as `list_portable`.
    fn read_portable(
        &self,
        _path: &str,
        _content: PortableContent,
        _limit: u64,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        _receive: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Lets the empty file `file` hold nothing where nothing is written, instead of zeros.
    fn leave_holes(&self, _file: &std::fs::File) -> std::io::Result<()> {
        Ok(())
    }
    /// Opens the device holding `path` for file operations.
    fn portable_session(&self, _path: &str) -> std::io::Result<Box<dyn PortableSession>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Whether `connect_remote` may lift the refusal of the system error `code`, met `after`
    /// that long while listing `path`. No I/O.
    fn sign_in_may_help(
        &self,
        _path: &str,
        _code: Option<i32>,
        _after: std::time::Duration,
    ) -> bool {
        false
    }
    /// The system's own credential dialog for a prompt of `connect_remote` that carries
    /// `system_dialog`, over the window `owner` (Windows). Blocking.
    fn ask_with_system_dialog(
        &self,
        _prompt: &RemotePrompt,
        _title: &str,
        _message: &str,
        _owner: Option<u64>,
    ) -> RemoteAnswer {
        RemoteAnswer::Cancel
    }
    /// Mounts or signs in to the location when needed, asking `ask` for credentials or a
    /// choice; setting `cancel` gives up. Blocking.
    fn connect_remote(
        &self,
        _uri: &str,
        _ask: &mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<RemoteLocation, RemoteError> {
        Err(RemoteError::Unsupported)
    }

    fn is_network_path(&self, path: &std::path::Path) -> bool;
    /// How long a folder listing waits for the server holding `path` before giving up,
    /// the read left behind; `None` waits as long as the file system does.
    fn listing_limit(&self, _path: &std::path::Path) -> Option<std::time::Duration> {
        None
    }
    /// Whether listing a folder at `path` asks the device about each of its files, as MTP
    /// does: what it holds is then not read ahead.
    fn lists_file_by_file(&self, _path: &std::path::Path) -> bool {
        false
    }
    /// Whether deleting on this path's volume can recycle, known before asking:
    /// Windows has no Recycle Bin on shares, SUBST, removable or optical drives.
    /// Blocking; call on a background worker.
    fn has_recycle_bin(&self, _path: &std::path::Path) -> bool {
        true
    }
    /// Whether the volume at this drive root refuses writes: optical disc,
    /// disk image, locked card. Blocking; never call it on a network drive.
    fn volume_is_read_only(&self, _root: &std::path::Path) -> bool {
        false
    }
    /// Where `path` lies, not followed if it is a link; `None` where unknown, and walks
    /// are then not held to their mount. Blocking.
    fn mount_place(&self, _path: &std::path::Path) -> Option<MountPlace> {
        None
    }
    /// Whether the user may not create, rename or remove entries in this folder, as
    /// Nautilus greys its write actions; false when unknown. Blocking.
    fn folder_denies_writes(&self, path: &std::path::Path) -> bool {
        self.folder_write_refusal(path).is_some()
    }
    /// Why, where the system tells a read-only volume from a missing right. Blocking.
    fn folder_write_refusal(&self, _path: &std::path::Path) -> Option<std::io::Error> {
        None
    }
    /// Whether the user's rights alone refuse `change`, on a local volume that takes writes,
    /// and the system can ask for an administrator there. Asks nothing. Blocking.
    fn administrator_reach(&self, _change: ProtectedChange<'_>) -> bool {
        false
    }
    /// Has the system ask the user for administrator rights, over the native window `owner`, to act
    /// in `folder`. Setting `cancel` gives up where the system allows it. Blocking for as long
    /// as the user takes to answer.
    fn administrator(
        &self,
        _folder: &std::path::Path,
        _owner: Option<u64>,
        _cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<std::sync::Arc<dyn Administrator>, AdministratorError> {
        Err(AdministratorError::Unavailable("Unsupported".into()))
    }
    /// Whether what an administrator recycles goes to this user's own Recycle Bin, where they
    /// see it and can restore it. Asks nothing.
    fn administrator_recycles(&self) -> bool {
        false
    }
    /// Whether the volume of this folder is still there, asked after a failure: a disk
    /// pulled out or a share gone fails every item. Blocking.
    fn volume_answers(&self, folder: &std::path::Path) -> bool {
        folder.metadata().is_ok()
    }
    /// The size no file may exceed on this folder's volume, when the system reports a larger
    /// one as a full disk.
    fn largest_file(&self, _folder: &std::fs::File) -> Option<u64> {
        None
    }
    /// Which of the `subfolders` listed in `folder` deny writes, as `folder_denies_writes`;
    /// empty where asking each one would cost too much. Blocking.
    fn denied_subfolders(
        &self,
        _folder: &std::path::Path,
        _subfolders: Vec<String>,
    ) -> Vec<String> {
        Vec::new()
    }
    /// The entries of `folder` the user may not rename or remove although the folder
    /// accepts writes, as in a sticky `/tmp`. Blocking.
    fn undeletable_entries(&self, _folder: &std::path::Path) -> Vec<String> {
        Vec::new()
    }
    /// Blocking network operations; call on a background worker.
    fn map_network_drive(
        &self,
        letter: String,
        path: String,
        reconnect: bool,
        username: Option<String>,
        password: Option<String>,
    ) -> Result<(), String>;
    fn disconnect_network_drive(
        &self,
        path: String,
        force: bool,
    ) -> Result<(), NetworkDisconnectError>;

    fn office_text_preview(&self, path: String) -> Result<String, crate::models::CommandError>;

    /// Complete document for the Viewer, as `tag<TAB>text` lines.
    fn office_document(&self, path: String) -> Result<String, crate::models::CommandError>;

    /// Complete-or-error search text. Windows must never fall back to local parsing.
    fn office_search_text(
        &self,
        _path: &std::path::Path,
        _checkpoint: &dyn Fn() -> std::io::Result<()>,
    ) -> std::io::Result<String> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    /// Audio tags and already decoded cover pixels; called away from the UI thread.
    fn audio_metadata(
        &self,
        path: &std::path::Path,
    ) -> std::io::Result<oxyde_preview_protocol::audio::AudioMetadata> {
        let bytes = self.run_preview_worker("audio-metadata", path)?;
        if bytes.len() > oxyde_preview_protocol::audio::MAX_REPLY {
            return Err(std::io::Error::other(
                "Audio metadata reply exceeds its limit",
            ));
        }
        let metadata: oxyde_preview_protocol::audio::AudioMetadata =
            serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
        metadata.validate()?;
        Ok(metadata)
    }

    /// Starts a thumbnail decoder ahead of the first folder of images.
    fn warm_thumbnails(&self) {}
    /// Prepares the reader of archive listings ahead of the first archive.
    fn warm_archive_listings(&self) {}
    /// Starts the Viewer's image decoder ahead of its first image.
    fn warm_viewer_images(&self) {}
    /// Ends the Viewer's image decoder while it shows other content.
    fn release_viewer_images(&self) {}

    #[doc(hidden)]
    fn run_pdf_session_worker(&self, _path: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "PDF session worker unavailable",
        ))
    }
    #[doc(hidden)]
    fn run_pdf_preview_session_worker(&self) -> std::io::Result<()> {
        Err(std::io::Error::other(
            "PDF previews unavailable on this platform",
        ))
    }
    #[doc(hidden)]
    fn run_video_thumbnail_session_worker(&self) -> std::io::Result<()> {
        Err(std::io::Error::other(
            "Video thumbnail sessions unavailable on this platform",
        ))
    }
    /// Brings the media decoders' plugin registry up to date; opens no document.
    #[doc(hidden)]
    fn run_media_registry_worker(&self) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Media registry worker unavailable",
        ))
    }

    fn volumes(&self) -> &dyn Volumes;
    /// Install on the native window's UI thread; never changes system preferences.
    fn install_disk_image_autoplay_handler(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Ouvre un fichier ou dossier avec l'application par défaut de l'OS.
    fn open_item(&self, path: &str) -> Result<(), String>;
    /// Whether opening a program asks before running it, rather than `open_item` doing it.
    fn runs_programs(&self) -> bool {
        false
    }
    /// What `path` is when the system can run it as a program; None for documents, which
    /// `open_item` opens. Reads its first bytes: off the UI thread.
    fn program_at(&self, _path: &str) -> Option<Program> {
        None
    }
    /// `program_at` for each of `paths`, in their order. A folder that does not answer is
    /// waited for once: what is left in it is taken for documents.
    fn programs_at(&self, paths: &[String]) -> Vec<Option<Program>> {
        paths.iter().map(|path| self.program_at(path)).collect()
    }
    /// Runs the program asked about, with `files` it was given, in a terminal that then
    /// waits for Enter after `closing_prompt` when `terminal` is set. Waits a moment for
    /// one that fails at once.
    fn run_program(
        &self,
        _path: &str,
        _program: &Program,
        _files: &[String],
        _terminal: bool,
        _closing_prompt: &str,
    ) -> Result<(), RunError> {
        Err(RunError::Other(
            "Programs cannot be run on this system".into(),
        ))
    }
    /// What dropping files on the file at `path` does; None for one that takes none. Reads
    /// the file and asks the system, as long as its mount takes to answer: keep it off the
    /// UI thread.
    fn drop_on_file(&self, _path: &str) -> Option<DropOnFile> {
        None
    }
    /// Hands `files` to the file at `path` as the system's own drop does, for a
    /// `DropOnFile::Shell`. Blocks as long as the system shows a question or an error.
    fn drop_on_shell_file(&self, _path: &str, _files: &[String]) -> Result<(), RunError> {
        Err(RunError::Other(
            "Files cannot be dropped on a program on this system".into(),
        ))
    }
    /// Shows a text program in an application, without running it.
    fn show_program(&self, _path: &str, _program: &Program) -> Result<(), RunError> {
        Err(RunError::NoViewer)
    }
    /// Whether Oxyde offers its own « Open With » for files, rather than the system menu's.
    fn offers_open_with(&self) -> bool {
        false
    }
    /// Applications able to open every one of `paths`, the default first.
    fn open_with_choices(
        &self,
        _paths: &[String],
    ) -> Result<Vec<crate::models::ApplicationChoice>, String> {
        Err("Open With is not available on this system".into())
    }
    /// Opens `paths` with the application `id`; `remember` makes it their types' default.
    fn open_with(&self, _id: &str, _paths: &[String], _remember: bool) -> Result<(), String> {
        Err("Open With is not available on this system".into())
    }
    /// Whether « Open With » takes these files together.
    fn open_with_applies(&self, _paths: &mut dyn Iterator<Item = &str>) -> bool {
        true
    }
    /// Shows the system's own application chooser for `paths` over `owner`, on a thread
    /// of its own; false when the system has none, leaving the choice to Oxyde's prompt.
    fn choose_open_with_application(
        &self,
        _paths: &[String],
        _owner: Option<raw_window_handle::RawWindowHandle>,
    ) -> bool {
        false
    }
    /// Whether other applications open folders with Oxyde; None when the system offers
    /// no such choice, or names no installed Oxyde to choose. Reads files: off the UI thread.
    fn opens_folders_by_default(&self) -> Option<bool> {
        None
    }
    /// Makes Oxyde the default for folders and returns the application it replaces, or
    /// gives folders back to `previous`, the system's default without it.
    fn open_folders_by_default(
        &self,
        _enabled: bool,
        _previous: Option<&str>,
    ) -> Result<Option<String>, String> {
        Err("Choosing the default for folders is not available on this system".into())
    }
    /// Whether applications choose their files with Oxyde, through the desktop portal
    /// or in place of the Windows dialogs; None when the system has no portal, or names
    /// no Oxyde it could start. Reads files: off the UI thread.
    fn chooses_files(&self) -> Option<bool> {
        None
    }
    /// Makes Oxyde the portal's file chooser, or gives that back to the previous one.
    /// Writes files and restarts the portal: off the UI thread.
    fn choose_files(&self, _enabled: bool) -> Result<(), String> {
        Err("Choosing files for other applications is not available on this system".into())
    }
    /// Gives the dialogs of other applications back to the system, before Oxyde is
    /// uninstalled.
    fn withdraw_from_file_choosers(&self) {}
    /// Whether this system offers to open a folder in a terminal.
    fn offers_terminal(&self) -> bool {
        false
    }
    fn open_terminal(&self, _path: &str) -> Result<(), String> {
        Err("Opening a terminal is not available on this system".into())
    }

    fn quick_access(&self) -> &dyn QuickAccess;
    /// Best-effort native name of a virtual Shell item; ordinary properties keep their fallback.
    fn shell_item_friendly_name(&self, path: &str) -> Result<Option<String>, String> {
        let _ = path;
        Ok(None)
    }
    /// Starts `application` with `path` as its only argument: the viewer the user
    /// chose for Space, both known to exist.
    fn launch_viewer_application(
        &self,
        application: &std::path::Path,
        path: &std::path::Path,
    ) -> std::io::Result<()> {
        let _ = (application, path);
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Quick previewers installed that open the file given as their argument, offered
    /// for Space before the user looks for one.
    fn installed_viewer_applications(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    fn shortcut_info(&self, path: &std::path::Path) -> Option<crate::models::ShortcutInfo>;
    fn set_shortcut_info(
        &self,
        path: &str,
        info: &crate::models::ShortcutInfo,
    ) -> Result<(), String>;

    /// Unix permissions shown by the Permissions tab; None where the system shows
    /// its own (Windows) or the item cannot be read.
    fn unix_permissions(
        &self,
        _path: &std::path::Path,
    ) -> Option<crate::models::permissions::UnixPermissions> {
        None
    }
    /// The process umask, which new files receive; None where it cannot be read.
    fn umask(&self) -> Option<u32> {
        None
    }
    /// Type and description from the system's MIME database; None on Windows.
    fn mime_type(
        &self,
        _path: &std::path::Path,
        _is_dir: bool,
        _language: &str,
    ) -> Option<crate::models::MimeType> {
        None
    }
    /// The MIME type's name alone, as `mime_type` finds it; None on Windows.
    fn content_type(&self, _path: &std::path::Path, _is_dir: bool) -> Option<&'static str> {
        None
    }
    /// Whether a MIME type answers a file chooser's type, such as `image/png` or
    /// `image/*`, through the system's aliases and subclasses.
    fn content_type_matches(&self, mime: &str, pattern: &str) -> bool {
        mime.eq_ignore_ascii_case(pattern)
    }
    /// Stops between enclosed items once `cancel` is set.
    fn set_unix_permissions(
        &self,
        _path: &std::path::Path,
        _change: &crate::models::permissions::PermissionChange,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), crate::models::permissions::PermissionError> {
        Err(crate::models::permissions::PermissionError::Failed(
            "Unix permissions are unavailable on this platform".into(),
        ))
    }

    /// Affiche la boîte de dialogue propriétés native pour un fichier/dossier.
    fn show_properties_dialog(&self, path: &str);

    /// Opens native properties for a complete selection when supported by the OS.
    fn show_selection_properties(&self, paths: &[String]) -> Result<(), String> {
        match paths {
            [path] => {
                self.show_properties_dialog(path);
                Ok(())
            }
            _ => Err("Selection properties are unavailable on this platform".into()),
        }
    }

    /// Définit l'icône de l'application pour la barre des tâches et la fenêtre.
    fn set_application_icon(&self, window: raw_window_handle::RawWindowHandle, icon_bytes: &[u8]);

    /// Keep button drags active outside the client area. Called on the UI thread.
    fn install_pointer_capture(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Keep a non-modal tool window above its owning application window.
    /// Call on the UI thread with two application-owned native handles.
    fn set_window_owner(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Configure an application-owned, non-activating, mouse-transparent hover window.
    fn configure_hover_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Show beside the native pointer, constrained to its monitor, or hide with None.
    /// Tuple is (outer width, outer height, transparent inset), in logical pixels.
    /// The cursor offset applies to the visible frame, excluding that inset.
    /// UI thread only.
    fn place_hover_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        size: Option<(f32, f32, f32)>,
        scale: f32,
    ) -> Result<(), String>;

    /// Show a hidden hover window cloaked, so that it paints its next frame before
    /// `place_hover_window` reveals it: a hidden window paints nothing. UI thread only.
    fn ready_hover_window(
        &self,
        _window: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Set a fixed owner-client anchor (x, y, width, height), or follow the cursor.
    /// `above` always opens a non-beside popup over the anchor top.
    fn set_popup_anchor(
        &self,
        window: raw_window_handle::RawWindowHandle,
        bounds: Option<(f32, f32, f32, f32)>,
        open_left: bool,
        beside: bool,
        above: bool,
    ) -> Result<(), String>;

    /// Own a fixed dialog, disable its owner while shown and keep it centered
    /// over the owner. UI thread only; Win32 work is deferred to the message loop.
    fn configure_fixed_dialog(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Recenter the fixed dialogs of a moved or resized owner.
    fn follow_fixed_dialog_owner(
        &self,
        owner: raw_window_handle::RawWindowHandle,
    ) -> Result<(), String>;

    /// Keep a menu non-activating; interactive menus receive their form's queued
    /// keyboard input. Passive suggestions leave input in the source field.
    fn configure_menu_window(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        coordinate_owner: raw_window_handle::RawWindowHandle,
        interactive: bool,
    ) -> Result<(), String>;
    fn popup_point_to_owner(
        &self,
        window: raw_window_handle::RawWindowHandle,
        owner: raw_window_handle::RawWindowHandle,
        point: (f32, f32),
    ) -> Result<(f32, f32), String>;
    fn popup_family_active(&self, owner: raw_window_handle::RawWindowHandle) -> bool;
    fn popup_work_area_size(
        &self,
        window: raw_window_handle::RawWindowHandle,
    ) -> Result<(f32, f32), String>;

    fn file_clipboard(&self) -> &dyn FileClipboard;

    /// Puts a picture on the system clipboard. Returns whether the interface must write
    /// its PNG file itself. Call it on a background worker, as for files.
    fn set_clipboard_image(&self, _image: ClipboardImage<'_>) -> Result<bool, String> {
        Ok(true)
    }

    /// Builds a plain-data snapshot of an OS context menu for a file or folder. The OS
    /// keeps the menu (`NativeMenu::session`) for its commands and late submenus.
    fn native_context_menu_items(
        &self,
        path: &[String],
        is_background: bool,
    ) -> Result<crate::models::NativeMenu, String> {
        let _ = (path, is_background);
        Err("Native context menus are unavailable on this platform".to_string())
    }

    /// Starts reading the OS context menu of `path` without waiting, so that it is ready
    /// when asked for; a later read of the same items uses it. `pressed`: at the press whose
    /// release opens Oxyde's menu, rather than once that menu shows.
    fn prefetch_native_context_menu(&self, path: &[String], is_background: bool, pressed: bool) {
        let _ = (path, is_background, pressed);
    }

    /// The OS context menu of `path` if it was read just now. Does not wait.
    fn ready_native_context_menu(
        &self,
        path: &[String],
        is_background: bool,
    ) -> Option<crate::models::NativeMenu> {
        let _ = (path, is_background);
        None
    }

    /// As [`Self::native_context_menu_items`], but `None` for items whose menu is only read
    /// when the user asks for it, such as those of a server.
    fn early_native_context_menu(
        &self,
        path: &[String],
        is_background: bool,
    ) -> Result<Option<crate::models::NativeMenu>, String> {
        let _ = (path, is_background);
        Ok(None)
    }

    /// Loads what the first OS context menu would wait for, in the background.
    fn warm_native_context_menu(&self) {}

    /// The menus showing the OS context menu have closed: it may be let go, once a command
    /// picked as they closed has run.
    fn release_native_context_menu(&self) {}

    /// The entries of submenu `lazy` (`WinMenuItem::lazy`) of menu `session`, which its
    /// extension fills only when it opens.
    fn native_context_submenu_items(
        &self,
        session: u64,
        lazy: u32,
    ) -> Result<Vec<crate::models::WinMenuItem>, String> {
        let _ = (session, lazy);
        Err("Native context menus are unavailable on this platform".to_string())
    }

    #[cfg(target_os = "windows")]
    fn shell_new_templates(&self) -> std::io::Result<Vec<ShellNewTemplate>>;

    #[cfg(target_os = "windows")]
    fn execute_shell_new_command(
        &self,
        folder: &str,
        command: &ShellNewCommand,
    ) -> Result<(), String>;

    /// The user's templates folder, as Nautilus lists it under New Document.
    #[cfg(not(target_os = "windows"))]
    fn document_templates(&self, show_hidden: bool) -> DocumentTemplates;

    /// Copies a template into `folder` under the first free name of `names`.
    #[cfg(not(target_os = "windows"))]
    fn create_from_document_template(
        &self,
        folder: &std::path::Path,
        template: &std::path::Path,
        names: &mut dyn Iterator<Item = String>,
    ) -> std::io::Result<std::path::PathBuf>;

    #[cfg(target_os = "windows")]
    fn create_shell_new_file(
        &self,
        folder: &std::path::Path,
        template: &ShellNewTemplate,
        names: &mut dyn Iterator<Item = String>,
    ) -> std::io::Result<std::path::PathBuf>;

    /// Executes a command from the native context-menu snapshot of `session`.
    fn execute_native_context_menu_item(
        &self,
        path: &[String],
        item: &crate::models::WinMenuItem,
        is_background: bool,
        session: u64,
    ) -> Result<(), String> {
        let _ = (path, item, is_background, session);
        Err("Native context menus are unavailable on this platform".to_string())
    }
}

/// Told each item a removal leaves in place; its error ends the removal.
pub type RefusedRemoval<'a> =
    &'a (dyn Fn(&std::path::Path, std::io::Error) -> std::io::Result<()> + Sync);
pub type CloudStatusProbe =
    Box<dyn Fn(&std::path::Path, &std::fs::Metadata) -> Option<crate::models::CloudStatus>>;

mod media;
pub use media::*;
#[path = "hardware.rs"]
pub mod hardware_paths;
pub mod pdf_text;
pub mod preview_cache_names;
#[cfg(windows)]
mod shell_new;
pub mod thumbnail_cache;
pub mod video_thumbnail;
#[cfg(windows)]
pub use shell_new::*;
#[cfg(not(windows))]
mod desktop;
#[cfg(not(windows))]
pub use desktop::*;

/// A single service viewed through its portable and concrete interfaces.
/// The concrete view preserves the caller's pixel types without linking codecs.
pub trait Installed: std::any::Any + Send + Sync {
    fn service(&self) -> &dyn Platform;
    /// A `&'static dyn MediaPlatform` of the host's buffers, for `media_platform`.
    fn media(&self) -> &(dyn std::any::Any + Send + Sync);
}

enum Registration {
    Application(&'static dyn Installed),
    // Keep the concrete service in headless helpers. Constructing the full
    // vtable would link desktop and media code into the archive sandbox.
    #[cfg(not(windows))]
    Archive(&'static (dyn std::any::Any + Send + Sync)),
}

static INSTANCE: std::sync::OnceLock<Registration> = std::sync::OnceLock::new();

fn register(instance: Registration) {
    assert!(INSTANCE.set(instance).is_ok(), "Platform already installed");
}

pub fn install(instance: &'static dyn Installed) {
    register(Registration::Application(instance));
}

#[cfg(not(windows))]
pub fn install_archive<T: Platform + 'static>(instance: &'static T) {
    register(Registration::Archive(instance));
}

#[cfg(not(windows))]
pub fn installed_archive<T: Platform + 'static>() -> &'static T {
    match INSTANCE.get() {
        Some(Registration::Archive(service)) => {
            service.downcast_ref().expect("unexpected archive platform")
        }
        _ => panic!("Archive platform must be installed before use"),
    }
}

pub fn installed() -> &'static dyn Installed {
    match INSTANCE.get() {
        Some(Registration::Application(service)) => *service,
        _ => panic!("Platform must be installed before use"),
    }
}

pub fn platform() -> &'static dyn Platform {
    installed().service()
}
