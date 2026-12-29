//! GVfs through GIO, as Nautilus uses it: mounting with credentials, enumerating the
//! network and the shares of a server, and mounted shares at their local FUSE path.
use super::VolumeError;
use super::{PasswordSave, RemoteAnswer, RemoteError, RemoteLocation, RemotePrompt};
use library::{gio, GError, Gio, Object};
use std::ffi::{c_char, c_uint, c_void, CStr, CString};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub(super) mod administrator;
pub(super) mod applications;
mod cancellation;
pub(super) mod kept_thumbnails;
mod library;
pub(super) mod phone_names;
pub(super) mod servers;
pub(super) mod whole_files;

// GIOErrorEnum.
const ALREADY_MOUNTED: i32 = 17;
const CANCELLED: i32 = 19;
const BUSY: i32 = 26;
const FAILED_HANDLED: i32 = 30;
// GFileType.
const DIRECTORY: c_uint = 2;
const SHORTCUT: c_uint = 5;
const MOUNTABLE: c_uint = 6;

/// Schemes GVfs mounts that Oxyde opens, `network` being the neighborhood.
const SCHEMES: &[&str] = &[
    "smb", "sftp", "ftp", "ftps", "dav", "davs", "dav+sd", "davs+sd", "afp", "nfs", "network",
];
/// An unattended call (listing, unmounting) gives up on a server that does not answer.
pub(super) const UNATTENDED: Duration = Duration::from_secs(30);
const NO_ANSWER: &str = "The server did not answer in time";

/// Mount types under the FUSE folder that the drive list shows as network shares.
const NETWORK_MOUNTS: &[&str] = &[
    "smb-share",
    "sftp",
    "ftp",
    "ftps",
    "dav",
    "davs",
    "dav+sd",
    "davs+sd",
    "afp-volume",
    "nfs",
];
/// Mount types of the phones and cameras plugged in: MTP, PTP, then Apple's own protocol.
const DEVICE_MOUNTS: &[&str] = &["mtp", "gphoto2", "afc"];

pub(super) fn is_remote_uri(text: &str) -> bool {
    text.split_once("://").is_some_and(|(scheme, _)| {
        SCHEMES
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
    })
}

/// A GVfs object, released when dropped.
struct Owned(&'static Gio, Object);

impl Owned {
    fn new(gio: &'static Gio, object: Object) -> Option<Self> {
        // Lazily: a null pointer must never reach `drop`.
        (!object.is_null()).then(|| Self(gio, object))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the pointer came with a reference this value owns.
        unsafe { (self.0.g_object_unref)(self.1) }
    }
}

/// Async calls complete in the context that is the thread default when they start.
struct ThreadContext(&'static Gio, Object);

impl ThreadContext {
    fn new(gio: &'static Gio) -> Self {
        // SAFETY: a new context, made default for this thread until dropped.
        unsafe {
            let context = (gio.g_main_context_new)();
            (gio.g_main_context_push_thread_default)(context);
            Self(gio, context)
        }
    }

    fn run_until(&self, done: &dyn Fn() -> bool) {
        while !done() {
            // SAFETY: the context belongs to this thread.
            unsafe { (self.0.g_main_context_iteration)(self.1, 1) };
        }
    }
}

impl Drop for ThreadContext {
    fn drop(&mut self) {
        // SAFETY: pushed by `new` on this thread.
        unsafe {
            (self.0.g_main_context_pop_thread_default)(self.1);
            (self.0.g_main_context_unref)(self.1);
        }
    }
}

struct Failure {
    code: Option<i32>,
    message: String,
}

/// Takes the error, `code` set for the GIO domain alone.
unsafe fn failure(gio: &Gio, error: *mut GError) -> Failure {
    // SAFETY: GIO filled `error`, which the caller owns.
    unsafe {
        let code = ((*error).domain == (gio.g_io_error_quark)()).then_some((*error).code);
        let message = borrowed((*error).message);
        (gio.g_error_free)(error);
        Failure { code, message }
    }
}

fn remote_error(failure: Failure) -> RemoteError {
    match failure.code {
        Some(CANCELLED | FAILED_HANDLED) => RemoteError::Cancelled,
        _ => RemoteError::Other(failure.message),
    }
}

unsafe fn borrowed(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: GIO strings end with a NUL.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

unsafe fn taken(gio: &Gio, text: *mut c_char) -> Option<Vec<u8>> {
    if text.is_null() {
        return None;
    }
    // SAFETY: an allocated GIO string, freed once read.
    unsafe {
        let bytes = CStr::from_ptr(text).to_bytes().to_vec();
        (gio.g_free)(text.cast());
        Some(bytes)
    }
}

fn text(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

fn file_for_uri(gio: &'static Gio, uri: &str) -> Result<Owned, RemoteError> {
    // SAFETY: GIO parses any text; an invalid URI gives a file whose calls fail.
    Owned::new(gio, unsafe { (gio.g_file_new_for_uri)(text(uri).as_ptr()) })
        .ok_or_else(|| RemoteError::Other(format!("Invalid location {uri}")))
}

fn local_path(gio: &Gio, file: &Owned) -> Option<PathBuf> {
    // SAFETY: a live file; the path is copied then freed.
    unsafe { taken(gio, (gio.g_file_get_path)(file.1)) }
        .map(|bytes| PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

fn uri_of(gio: &Gio, file: Object) -> String {
    // SAFETY: a live file; the URI is copied then freed.
    unsafe { taken(gio, (gio.g_file_get_uri)(file)) }
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// Mounts the location when GVfs has not, asking `ask` whenever the server wants
/// credentials, again after a refused answer. Setting `cancel` gives up.
pub(super) fn connect(
    uri: &str,
    ask: &mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
    cancel: &AtomicBool,
) -> Result<RemoteLocation, RemoteError> {
    let gio = gio().ok_or(RemoteError::Unsupported)?;
    let file = file_for_uri(gio, uri)?;
    // The user may take their time with credentials, and cancels themselves.
    mount(gio, &file, ask, cancel, None)?;
    Ok(
        match local_path(gio, &file).or_else(|| mount_root_path(uri)) {
            Some(path) => {
                appear(&path);
                RemoteLocation::Local(path)
            }
            None => RemoteLocation::Browse(uri_of(gio, file.1)),
        },
    )
}

/// The FUSE path of a mounted share whose URI GIO cannot map: a DNS-SD WebDAV service,
/// such as GNOME's personal file sharing, mounts under a root URI whose host is escaped
/// once more than the URI the network list gives, and GIO then says it is not mounted.
fn mount_root_path(uri: &str) -> Option<PathBuf> {
    mounts()
        .into_iter()
        .find(|mount| same_location(&mount.uri, uri))
        .map(|mount| mount.path)
}

/// Whether two URIs, however escaped, name the same mount.
pub(super) fn same_location(left: &str, right: &str) -> bool {
    unescaped(left) == unescaped(right)
}

/// A URI with every escaping level undone, without its trailing slash, for comparisons.
fn unescaped(uri: &str) -> String {
    let mut text = uri.trim_end_matches('/').to_string();
    loop {
        let bytes = text.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            let hex = bytes
                .get(index + 1..index + 3)
                .and_then(|pair| std::str::from_utf8(pair).ok())
                .and_then(|pair| u8::from_str_radix(pair, 16).ok());
            match (bytes[index], hex) {
                (b'%', Some(byte)) => {
                    decoded.push(byte);
                    index += 3;
                }
                (byte, _) => {
                    decoded.push(byte);
                    index += 1;
                }
            }
        }
        let next = String::from_utf8_lossy(&decoded).into_owned();
        if next == text {
            return text.to_lowercase();
        }
        text = next;
    }
}

/// `gvfsd-fuse` learns of a mount by signal, after GIO: its folder can lag behind,
/// especially right after the same share was unmounted.
fn appear(path: &Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::fs::symlink_metadata(path).is_err() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Mounts the phone or camera at `uri`, within `UNATTENDED`, and returns its FUSE folder.
/// What the device asks meanwhile, such as unlocking an iPhone, is the error to show: it
/// is answered on the device, then by another attempt.
pub(super) fn mount_device(uri: &str) -> Result<PathBuf, VolumeError> {
    let unavailable = || VolumeError::Other("GIO unavailable".into());
    let gio = gio().ok_or_else(unavailable)?;
    let failed = |error, asked: Option<String>| match (error, asked) {
        (_, Some(asked)) => VolumeError::Other(asked),
        (RemoteError::Other(message), None) => VolumeError::Other(message),
        (RemoteError::Cancelled, None) => VolumeError::Cancelled,
        (RemoteError::Unsupported, None) => unavailable(),
        // Answers of a sign-in, which GVfs does not give.
        (error, None) => VolumeError::Other(error.to_string()),
    };
    let file = file_for_uri(gio, uri).map_err(|error| failed(error, None))?;
    let mut asked = None;
    let mut ask = |prompt: &RemotePrompt| {
        asked = Some(prompt.message.clone());
        RemoteAnswer::Cancel
    };
    let never = AtomicBool::new(false);
    mount(gio, &file, &mut ask, &never, Some(UNATTENDED)).map_err(|error| failed(error, asked))?;
    let path = local_path(gio, &file)
        .ok_or_else(|| VolumeError::Other("The FUSE folder of GVfs is missing".into()))?;
    appear(&path);
    Ok(path)
}

struct Asking<'a> {
    gio: &'static Gio,
    ask: &'a mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
    asked: bool,
    /// The user turned down a question: the failure that follows is theirs, not an error.
    declined: bool,
}

#[derive(Default)]
struct Finished {
    done: std::cell::Cell<bool>,
    error: std::cell::Cell<Option<Failure>>,
}

/// `limit` bounds the whole mount, questions included.
fn mount(
    gio: &'static Gio,
    file: &Owned,
    ask: &mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
    cancel: &AtomicBool,
    limit: Option<Duration>,
) -> Result<(), RemoteError> {
    try_mount(gio, file, ask, cancel, limit).map_err(|refusal| match refusal {
        MountRefusal::Unsupported => RemoteError::Unsupported,
        MountRefusal::NoAnswer => RemoteError::Other(NO_ANSWER.into()),
        MountRefusal::Declined => RemoteError::Cancelled,
        MountRefusal::Failed(failure) => remote_error(failure),
    })
}

enum MountRefusal {
    Unsupported,
    NoAnswer,
    Declined,
    Failed(Failure),
}

fn try_mount(
    gio: &'static Gio,
    file: &Owned,
    ask: &mut dyn FnMut(&RemotePrompt) -> RemoteAnswer,
    cancel: &AtomicBool,
    limit: Option<Duration>,
) -> Result<(), MountRefusal> {
    let context = ThreadContext::new(gio);
    // SAFETY: a new object, released at the end of this call.
    let operation = Owned::new(gio, unsafe { (gio.g_mount_operation_new)() })
        .ok_or(MountRefusal::Unsupported)?;
    let mut asking = Asking {
        gio,
        ask,
        asked: false,
        declined: false,
    };
    let finished = Finished::default();
    let watched = cancellation::watched(gio, cancel, limit, |cancellable| {
        // SAFETY: `asking` and `finished` outlive the loop that runs the callbacks; the
        // handlers are disconnected before `asking` goes out of scope.
        unsafe {
            let data: *mut c_void = (&raw mut asking).cast();
            let handlers = [
                (gio.g_signal_connect_data)(
                    operation.1,
                    c"ask-password".as_ptr(),
                    ask_password as *const c_void,
                    data,
                    std::ptr::null(),
                    0,
                ),
                (gio.g_signal_connect_data)(
                    operation.1,
                    c"ask-question".as_ptr(),
                    ask_question as *const c_void,
                    data,
                    std::ptr::null(),
                    0,
                ),
            ];
            (gio.g_file_mount_enclosing_volume)(
                file.1,
                0,
                operation.1,
                cancellable,
                Some(mounted),
                (&raw const finished).cast_mut().cast(),
            );
            context.run_until(&|| finished.done.get());
            for handler in handlers {
                (gio.g_signal_handler_disconnect)(operation.1, handler);
            }
            finished.error.take()
        }
    })
    .ok_or(MountRefusal::Unsupported)?;
    match watched.result {
        None => Ok(()),
        Some(Failure {
            code: Some(ALREADY_MOUNTED),
            ..
        }) => Ok(()),
        Some(_) if watched.expired => Err(MountRefusal::NoAnswer),
        Some(_) if asking.declined => Err(MountRefusal::Declined),
        Some(failure) => Err(MountRefusal::Failed(failure)),
    }
}

unsafe extern "C" fn mounted(source: Object, result: Object, data: *mut c_void) {
    // SAFETY: `data` is the `Finished` of `mount`, still on its stack.
    unsafe {
        let finished = &*data.cast::<Finished>();
        let gio = gio().expect("GIO loaded before mounting");
        let mut error = std::ptr::null_mut();
        if (gio.g_file_mount_enclosing_volume_finish)(source, result, &mut error) == 0
            && !error.is_null()
        {
            finished.error.set(Some(failure(gio, error)));
        }
        finished.done.set(true);
    }
}

unsafe extern "C" fn ask_password(
    operation: Object,
    message: *const c_char,
    user: *const c_char,
    domain: *const c_char,
    flags: c_uint,
    data: *mut c_void,
) {
    // SAFETY: `data` is the `Asking` of `mount`; GIO strings are NUL-terminated.
    unsafe {
        let asking = &mut *data.cast::<Asking>();
        let prompt = RemotePrompt {
            message: borrowed(message),
            user: borrowed(user),
            domain: borrowed(domain),
            needs_password: flags & 1 != 0,
            needs_user: flags & 2 != 0,
            needs_domain: flags & 4 != 0,
            saving: flags & 8 != 0,
            anonymous: flags & 16 != 0,
            retry: asking.asked,
            choices: Vec::new(),
            system_dialog: None,
        };
        asking.asked = true;
        let gio = asking.gio;
        // GMountOperationResult: handled, aborted.
        let reply = match (asking.ask)(&prompt) {
            RemoteAnswer::Login {
                user,
                domain,
                password,
                save,
            } => {
                (gio.g_mount_operation_set_anonymous)(operation, 0);
                (gio.g_mount_operation_set_username)(operation, text(&user).as_ptr());
                (gio.g_mount_operation_set_domain)(operation, text(&domain).as_ptr());
                (gio.g_mount_operation_set_password)(operation, text(&password).as_ptr());
                // GPasswordSave, in declaration order.
                let save = match save {
                    PasswordSave::Never => 0,
                    PasswordSave::Session => 1,
                    PasswordSave::Permanently => 2,
                };
                (gio.g_mount_operation_set_password_save)(operation, save);
                0
            }
            RemoteAnswer::Anonymous => {
                (gio.g_mount_operation_set_anonymous)(operation, 1);
                0
            }
            RemoteAnswer::Cancel | RemoteAnswer::Choice(_) => 1,
        };
        (gio.g_mount_operation_reply)(operation, reply);
    }
}

/// GVfs asks a question with choices, such as accepting an unknown SFTP host key.
unsafe extern "C" fn ask_question(
    operation: Object,
    message: *const c_char,
    choices: *const *const c_char,
    data: *mut c_void,
) {
    // SAFETY: `data` is the `Asking` of `mount`; `choices` ends with a null pointer.
    unsafe {
        let asking = &mut *data.cast::<Asking>();
        let mut list = Vec::new();
        while !choices.is_null() && !(*choices.add(list.len())).is_null() {
            list.push(borrowed(*choices.add(list.len())));
        }
        let prompt = RemotePrompt {
            message: borrowed(message),
            choices: list,
            ..Default::default()
        };
        let gio = asking.gio;
        // GVfs offers to go on first, then to give up.
        let reply = match (asking.ask)(&prompt) {
            RemoteAnswer::Choice(0) => {
                (gio.g_mount_operation_set_choice)(operation, 0);
                0
            }
            RemoteAnswer::Choice(index) if index < prompt.choices.len() => {
                asking.declined = true;
                (gio.g_mount_operation_set_choice)(operation, index as i32);
                0
            }
            _ => {
                asking.declined = true;
                1
            }
        };
        (gio.g_mount_operation_reply)(operation, reply);
    }
}

/// A server, share or folder of the network list, by the URI that opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RemoteChild {
    pub name: String,
    pub uri: String,
    pub directory: bool,
}

/// Lists a mounted location, such as `network:///` or `smb://server/`, within
/// `UNATTENDED` in all.
pub(super) fn children(uri: &str) -> Result<Vec<RemoteChild>, RemoteError> {
    children_within(uri, UNATTENDED)
}

pub(super) fn children_within(uri: &str, limit: Duration) -> Result<Vec<RemoteChild>, RemoteError> {
    let gio = gio().ok_or(RemoteError::Unsupported)?;
    let parent = file_for_uri(gio, uri)?;
    let started = std::time::Instant::now();
    let never = AtomicBool::new(false);
    // A refresh or a reopened tab mounts again with saved credentials, never a prompt.
    mount(
        gio,
        &parent,
        &mut |_| RemoteAnswer::Cancel,
        &never,
        Some(limit),
    )?;
    let limit = limit.saturating_sub(started.elapsed());
    let watched = cancellation::watched(gio, &never, Some(limit), |cancellable| {
        enumerate(gio, &parent, uri, cancellable)
    })
    .ok_or(RemoteError::Unsupported)?;
    match watched.result {
        Err(_) if watched.expired => Err(RemoteError::Other(NO_ANSWER.into())),
        result => result,
    }
}

/// What a place lets be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Access {
    pub write: bool,
    pub delete: bool,
}

/// None when `uri` does not say it, or not within `limit`.
pub(super) fn access(uri: &str, limit: Duration) -> Option<Access> {
    let gio = gio()?;
    let file = file_for_uri(gio, uri).ok()?;
    let never = AtomicBool::new(false);
    let watched = cancellation::watched(gio, &never, Some(limit), |cancellable| {
        let mut error = std::ptr::null_mut();
        // SAFETY: a live file; the info and the error are released after use.
        unsafe {
            let info = (gio.g_file_query_info)(
                file.1,
                c"access::can-write,access::can-delete".as_ptr(),
                0,
                cancellable,
                &mut error,
            );
            if !error.is_null() {
                log::debug!("Access of {uri}: {}", failure(gio, error).message);
            }
            let info = Owned::new(gio, info)?;
            let allowed = |name: &CStr| {
                ((gio.g_file_info_has_attribute)(info.1, name.as_ptr()) != 0)
                    .then(|| (gio.g_file_info_get_attribute_boolean)(info.1, name.as_ptr()) != 0)
            };
            Some(Access {
                write: allowed(c"access::can-write")?,
                delete: allowed(c"access::can-delete")?,
            })
        }
    })?;
    watched.result
}

fn enumerate(
    gio: &'static Gio,
    parent: &Owned,
    uri: &str,
    cancellable: Object,
) -> Result<Vec<RemoteChild>, RemoteError> {
    // The neighborhood points at servers. A server's shares are named from its URI: their
    // target drops a non-default port and GIO's child of a server is `._share`.
    let targets = uri
        .get(..10)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("network://"));
    let mut error = std::ptr::null_mut();
    // SAFETY: a live file; the enumerator and each info are released after use.
    unsafe {
        let enumerator = (gio.g_file_enumerate_children)(
            parent.1,
            c"standard::name,standard::display-name,standard::type,standard::target-uri".as_ptr(),
            0,
            cancellable,
            &mut error,
        );
        let enumerator =
            Owned::new(gio, enumerator).ok_or_else(|| remote_error(failure(gio, error)))?;
        let mut children = Vec::new();
        loop {
            let info = (gio.g_file_enumerator_next_file)(enumerator.1, cancellable, &mut error);
            let Some(info) = Owned::new(gio, info) else {
                if !error.is_null() {
                    return Err(remote_error(failure(gio, error)));
                }
                return Ok(children);
            };
            let kind = (gio.g_file_info_get_file_type)(info.1);
            let target = borrowed((gio.g_file_info_get_attribute_string)(
                info.1,
                c"standard::target-uri".as_ptr(),
            ));
            let uri = if targets && !target.is_empty() {
                target
            } else if let Some((_, share)) = target
                .trim_end_matches('/')
                .rsplit_once('/')
                .filter(|_| kind == MOUNTABLE)
            {
                // A share of this server, by the server URI that keeps its port.
                format!("{}/{share}", uri.trim_end_matches('/'))
            } else {
                let child = Owned::new(
                    gio,
                    (gio.g_file_get_child)(parent.1, (gio.g_file_info_get_name)(info.1)),
                );
                child.map(|child| uri_of(gio, child.1)).unwrap_or_default()
            };
            if uri.is_empty() {
                continue;
            }
            children.push(RemoteChild {
                name: borrowed((gio.g_file_info_get_display_name)(info.1)),
                uri,
                directory: matches!(kind, DIRECTORY | SHORTCUT | MOUNTABLE),
            });
        }
    }
}

/// A network share or a device mounted by GVfs, whoever asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RemoteMount {
    pub path: PathBuf,
    pub name: String,
    pub uri: String,
}

/// GVfs mounts appear as folders of one FUSE mount, named after their mount spec.
/// GVfs's FUSE view waits on a server that stopped answering for as long as it does,
/// where GIO's own calls give up: a listing there gives up after `UNATTENDED`. Not that of a
/// phone, asked about each of its files: 30 ms each the first time, minutes for thousands.
pub(super) fn listing_limit(path: &Path) -> Option<Duration> {
    fuse_root()
        .is_some_and(|root| path.starts_with(&root) && !on_device_under(path, &root))
        .then_some(UNATTENDED)
}

pub(super) fn fuse_root() -> Option<PathBuf> {
    dirs::runtime_dir().map(|runtime| runtime.join("gvfs"))
}

/// Where a held file or folder now is.
pub(super) fn place(held: impl AsFd) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/self/fd/{}", held.as_fd().as_raw_fd())).ok()
}

/// Whether GVfs serves `file`, wherever it now is.
pub(super) fn on_gvfs(file: &std::fs::File) -> bool {
    fuse_root()
        .zip(place(file))
        .is_some_and(|(root, path)| path.starts_with(root))
}

/// Asks GVfs again for the size of `file`, before it is read. What is being written to a
/// phone has the size of an empty file until its writer closes it: when the folder is listed
/// meanwhile, the kernel keeps that size for a second, and reads no further.
pub(super) fn ask_size(file: &std::fs::File) -> std::io::Result<()> {
    use rustix::fs::{statx, AtFlags, StatxFlags};
    if on_gvfs(file) {
        let flags = AtFlags::EMPTY_PATH | AtFlags::STATX_FORCE_SYNC;
        statx(file, "", flags, StatxFlags::BASIC_STATS)?;
    }
    Ok(())
}

pub(super) fn network_mount_name(name: &std::ffi::OsStr) -> bool {
    mount_kind(name, NETWORK_MOUNTS)
}

fn device_mount_name(name: &std::ffi::OsStr) -> bool {
    mount_kind(name, DEVICE_MOUNTS)
}

fn mount_kind(name: &std::ffi::OsStr, kinds: &[&str]) -> bool {
    name.as_bytes()
        .split(|&byte| byte == b':')
        .next()
        .is_some_and(|kind| kinds.iter().any(|known| known.as_bytes() == kind))
}

/// Whether `path` is, or lies on, a phone or a camera mounted by GVfs.
pub(super) fn on_device(path: &Path) -> bool {
    fuse_root().is_some_and(|root| on_device_under(path, &root))
}

fn on_device_under(path: &Path, root: &Path) -> bool {
    device_root_under(path, root).is_some()
}

/// The folder where GVfs shows the phone or the camera holding `path`.
pub(super) fn device_root(path: &Path) -> Option<PathBuf> {
    device_root_under(path, &fuse_root()?)
}

fn device_root_under(path: &Path, root: &Path) -> Option<PathBuf> {
    let mount = path.strip_prefix(root).ok()?.iter().next()?;
    device_mount_name(mount).then(|| root.join(mount))
}

/// The address of the device holding `path`, mounted or not: GVfs names its folder after it,
/// as `mtp:host=Google_Pixel_8`.
pub(super) fn device_uri(path: &Path) -> Option<String> {
    mount_uri(&device_root(path)?)
}

fn mount_uri(mount: &Path) -> Option<String> {
    let (scheme, host) = mount.file_name()?.to_str()?.split_once(":host=")?;
    // Another parameter would follow a comma, which a value writes escaped.
    let host = host.split(',').next()?;
    Some(format!("{scheme}://{host}/"))
}

/// The name of the mount of GVfs holding `path`, which starts with its protocol.
fn mount_of(path: &Path) -> Option<Vec<u8>> {
    let root = fuse_root()?;
    let name = path.strip_prefix(root).ok()?.iter().next()?;
    Some(name.as_bytes().to_vec())
}

/// Whether `path` lies on a device GVfs reaches by MTP.
pub(super) fn on_phone(path: &Path) -> bool {
    mount_of(path).is_some_and(|mount| mount.starts_with(b"mtp:"))
}

/// Whether `path` lies on a camera or an iPhone GVfs reaches by PTP, whose files are read
/// whole when they are opened, which nothing stops.
pub(super) fn on_camera(path: &Path) -> bool {
    mount_of(path).is_some_and(|mount| mount.starts_with(b"gphoto2:"))
}

/// The folder of the iPhone whose photos hold `path`: GVfs names it after their maker.
pub(super) fn iphone_photos(path: &Path) -> Option<PathBuf> {
    let mount = mount_of(path).filter(|name| name.starts_with(b"gphoto2:host=Apple_Inc."))?;
    Some(fuse_root()?.join(std::ffi::OsStr::from_bytes(&mount)))
}

/// GIO's file at `path`, and whether GVfs answers for it rather than its FUSE folder.
fn file_at(gio: &'static Gio, path: &Path) -> Option<(Owned, bool)> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: a NUL-terminated path GIO copies.
    let file = Owned::new(gio, unsafe { (gio.g_file_new_for_path)(path.as_ptr()) })?;
    let by_phone = uri_of(gio, file.1).starts_with("mtp:");
    Some((file, by_phone))
}

pub(super) fn mounts() -> Vec<RemoteMount> {
    mounts_named(network_mount_name)
}

pub(super) fn device_mounts() -> Vec<RemoteMount> {
    mounts_named(device_mount_name)
}

fn mounts_named(wanted: fn(&std::ffi::OsStr) -> bool) -> Vec<RemoteMount> {
    let (Some(gio), Some(root)) = (gio(), fuse_root()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| wanted(&entry.file_name()))
        .filter_map(|entry| {
            let path = entry.path();
            let mount = enclosing_mount(gio, &path).ok()?;
            // SAFETY: a live mount; its name and root are copied then released.
            unsafe {
                let name = taken(gio, (gio.g_mount_get_name)(mount.1))
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())?;
                let root = Owned::new(gio, (gio.g_mount_get_root)(mount.1))?;
                Some(RemoteMount {
                    path,
                    name,
                    uri: uri_of(gio, root.1),
                })
            }
        })
        .collect()
}

fn enclosing_mount(gio: &'static Gio, path: &Path) -> Result<Owned, Failure> {
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| Failure {
        code: None,
        message: "Invalid path".into(),
    })?;
    let mut error = std::ptr::null_mut();
    // SAFETY: GIO maps a FUSE path back to its GVfs mount; both objects are released.
    unsafe {
        let file =
            Owned::new(gio, (gio.g_file_new_for_path)(path.as_ptr())).ok_or_else(|| Failure {
                code: None,
                message: "Invalid path".into(),
            })?;
        let mount = (gio.g_file_find_enclosing_mount)(file.1, std::ptr::null_mut(), &mut error);
        Owned::new(gio, mount).ok_or_else(|| failure(gio, error))
    }
}

/// Unmounts the GVfs share holding `path`, within `UNATTENDED`.
pub(super) fn unmount(path: &Path) -> Result<(), VolumeError> {
    let gio = gio().ok_or_else(|| VolumeError::Other("GIO unavailable".into()))?;
    // GVfs no longer knows the share: unmounted meanwhile, by Nautilus for instance, while
    // its FUSE folder can linger a moment.
    let Ok(mount) = enclosing_mount(gio, path) else {
        return Ok(());
    };
    let context = ThreadContext::new(gio);
    let finished = Finished::default();
    let watched = cancellation::watched(
        gio,
        &AtomicBool::new(false),
        Some(UNATTENDED),
        |cancellable| {
            // SAFETY: `finished` outlives the loop that runs the callback.
            unsafe {
                (gio.g_mount_unmount_with_operation)(
                    mount.1,
                    0,
                    std::ptr::null_mut(),
                    cancellable,
                    Some(unmounted),
                    (&raw const finished).cast_mut().cast(),
                );
            }
            context.run_until(&|| finished.done.get());
            finished.error.take()
        },
    )
    .ok_or_else(|| VolumeError::Other("GIO unavailable".into()))?;
    match watched.result {
        None => Ok(()),
        Some(_) if watched.expired => Err(VolumeError::Other(NO_ANSWER.into())),
        Some(Failure {
            code: Some(BUSY), ..
        }) => Err(VolumeError::Busy(Vec::new())),
        Some(Failure {
            code: Some(CANCELLED | FAILED_HANDLED),
            ..
        }) => Err(VolumeError::Cancelled),
        Some(failure) => Err(VolumeError::Other(failure.message)),
    }
}

unsafe extern "C" fn unmounted(source: Object, result: Object, data: *mut c_void) {
    // SAFETY: `data` is the `Finished` of `unmount`, still on its stack.
    unsafe {
        let finished = &*data.cast::<Finished>();
        let gio = gio().expect("GIO loaded before unmounting");
        let mut error = std::ptr::null_mut();
        if (gio.g_mount_unmount_with_operation_finish)(source, result, &mut error) == 0
            && !error.is_null()
        {
            finished.error.set(Some(failure(gio, error)));
        }
        finished.done.set(true);
    }
}

#[cfg(test)]
#[path = "linux_gio/tests.rs"]
mod tests;
