//! Codec workers: zero-capability LPAC, explicit inherited handles and a job
//! attached while the initial thread is suspended. No permissive fallback.
use super::windows_worker_budget::Pool;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::Arc;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::Isolation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::{FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO};
use windows::Win32::System::JobObjects::AssignProcessToJobObject;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::*;

fn native(e: windows::core::Error) -> io::Error {
    io::Error::other(e.to_string())
}
fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}
fn owned(raw: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(raw.0) }
}

mod identities;
mod profiles;
mod shared;
pub(super) use shared::release as release_shared_runtimes;
#[cfg(any(test, feature = "test-support"))]
pub(super) use shared::release_from as release_runtimes_from;

static RESERVE: identities::Reserve = identities::Reserve::new();

fn reserve() -> &'static identities::Reserve {
    #[cfg(test)]
    if let Some(own) = OWN_RESERVE.get() {
        return own;
    }
    &RESERVE
}

struct Profile {
    sid: PSID,
    identity: identities::Identity,
}
impl Profile {
    fn create() -> io::Result<Self> {
        profiles::sweep_once();
        // The moniker determines the package SID, which no other worker alive has. The
        // parent creates the bootstrap store and removes it before the initial thread resumes.
        let (identity, sid) = reserve()
            .register(|moniker| {
                let name = wide(moniker);
                unsafe {
                    CreateAppContainerProfile(
                        PCWSTR(name.as_ptr()),
                        PCWSTR(name.as_ptr()),
                        PCWSTR(name.as_ptr()),
                        None,
                    )
                }
            })
            .map_err(native)?;
        Ok(Self { sid, identity })
    }
    fn remove_before_execution(&mut self) -> io::Result<()> {
        let name = wide(self.identity.moniker());
        unsafe { DeleteAppContainerProfile(PCWSTR(name.as_ptr())) }.map_err(native)?;
        self.identity.registered = false;
        Ok(())
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        if self.identity.registered {
            if let Err(error) = self.remove_before_execution() {
                log::warn!(
                    "Archive LPAC bootstrap profile residue: {}: {error}",
                    self.identity.moniker()
                );
            }
        }
        unsafe {
            FreeSid(self.sid);
        }
    }
}

/// Handles prevent replacing the executable and staging directory until exit.
/// No checkout or global ACL is changed.
struct Runtime {
    binary: Option<File>,
    directory: Option<File>,
    _parents: Vec<File>,
    root: PathBuf,
}
impl Runtime {
    fn create(source: &Path, checkpoint: &dyn Fn() -> io::Result<()>) -> io::Result<Self> {
        checkpoint()?;
        // The executable's own links (Scoop `current`) are resolved once;
        // the ancestors held below must then be ordinary folders.
        let source = &crate::app_paths::real_path(source);
        let mut parents = retain_parents(source)?;
        let mut source_file = retain(source, false)?;
        const MAX_RUNTIME_BYTES: u64 = 128 * 1024 * 1024;
        if source_file.metadata()?.len() > MAX_RUNTIME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "Worker runtime exceeds its limit",
            ));
        }
        let temporary = super::windows_temporary::protected_dir()?;
        parents.extend(retain_parents(&temporary)?);
        let temp_handle = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(0x00200000 | 0x02000000)
            .open(&temporary)?;
        if temp_handle.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(
                "Archive temporary directory is a reparse point",
            ));
        }
        parents.push(temp_handle);
        sweep_stale_runtimes(&temporary);
        let root = tempfile::Builder::new()
            .prefix("oxyde-archive-lpac-")
            .tempdir_in(&temporary)?
            .keep();
        // From creation onward every failure uses the same exact-object cleanup.
        let mut runtime = Self {
            binary: None,
            directory: None,
            _parents: parents,
            root,
        };
        runtime.directory = Some(retain_for_delete(&runtime.root, true)?);
        // Any application package may read and run it, as Windows grants on an installed
        // program: the copy serves workers whose identities differ.
        let sddl = wide(format!(
            "D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)(A;OICI;GRGX;;;S-1-15-2-1)(A;OICI;GRGX;;;S-1-15-2-2)",
            parent_user_sid()?,
        ));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                1,
                &mut descriptor,
                None,
            )
        }
        .map_err(native)?;
        let path = wide(&runtime.root);
        let result = unsafe {
            SetFileSecurityW(
                PCWSTR(path.as_ptr()),
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                descriptor,
            )
        }
        .ok()
        .map_err(native);
        unsafe {
            LocalFree(Some(HLOCAL(descriptor.0)));
        }
        result?;
        let target = runtime.root.join("worker.exe");
        runtime.binary = Some(
            OpenOptions::new()
                .write(true)
                .access_mode(0x80000000 | 0x40000000 | 0x10000)
                .create_new(true)
                .share_mode(1)
                .open(&target)?,
        );
        let target_file = runtime
            .binary
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing staged binary"))?;
        use std::io::Read;
        let mut copy_bytes = [0; 64 * 1024];
        let mut copied = 0u64;
        // The source is held without write sharing: the bytes copied are its
        // content, so they are hashed here instead of reading it a second time.
        let mut source_hash = blake3::Hasher::new();
        loop {
            checkpoint()?;
            let count = source_file.read(&mut copy_bytes)?;
            if count == 0 {
                break;
            }
            copied += count as u64;
            if copied > MAX_RUNTIME_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "Worker runtime exceeds its limit",
                ));
            }
            source_hash.update(&copy_bytes[..count]);
            target_file.write_all(&copy_bytes[..count])?;
        }
        // No flush to disk: the loader maps the image through the same cache.
        // Overlap handles while downgrading from the creator's write access.
        // An image cannot be loaded while a writable file object is retained.
        let transition = OpenOptions::new().read(true).share_mode(7).open(&target)?;
        let created_id = file_id(target_file)?;
        require_identity(&transition, created_id)?;
        drop(runtime.binary.take());
        #[cfg(test)]
        HANDLE_TRANSITION_HOOK.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook(
                    &target,
                    runtime
                        .directory
                        .as_ref()
                        .expect("retained runtime directory"),
                );
            }
        });
        let binary = retain_for_delete(&target, false)?;
        // The reopened file is foreign if this fails: never enroll it in cleanup.
        require_identity(&binary, created_id)?;
        drop(transition);
        runtime.binary = Some(binary);
        let binary = runtime
            .binary
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing staged binary"))?;
        // Compare bytes through retained handles, never a second pathname read.
        let hash = |mut file: &File| -> io::Result<blake3::Hash> {
            let mut hasher = blake3::Hasher::new();
            let mut bytes = [0; 64 * 1024];
            loop {
                checkpoint()?;
                let count = file.read(&mut bytes)?;
                if count == 0 {
                    break;
                }
                hasher.update(&bytes[..count]);
            }
            Ok(hasher.finalize())
        };
        if source_hash.finalize() != hash(binary)? {
            return Err(io::Error::other("Archive runtime provenance mismatch"));
        }
        Ok(runtime)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // Delete only retained identities, never recurse or rediscover a path.
        if let Some(binary) = self.binary.take() {
            if let Err(error) = mark_delete(&binary) {
                log::warn!(
                    "Archive runtime file residue at {}: {error}",
                    self.root.display()
                );
            }
            drop(binary);
        }
        if let Some(directory) = self.directory.take() {
            if let Err(error) = mark_delete(&directory) {
                log::warn!(
                    "Archive runtime directory residue at {}: {error}",
                    self.root.display()
                );
            }
            drop(directory);
        }
    }
}
fn mark_delete(file: &File) -> io::Result<()> {
    super::windows_file_moves::remove(file)
}
fn file_id(file: &File) -> io::Result<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    }
    .map_err(native)?;
    Ok((info.VolumeSerialNumber, info.FileId.Identifier))
}
fn require_identity(file: &File, expected: (u64, [u8; 16])) -> io::Result<()> {
    if file_id(file)? != expected {
        return Err(io::Error::other("Archive runtime identity changed"));
    }
    Ok(())
}
fn retain_for_delete(path: &Path, directory: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(0x80000000 | 0x10000)
        .share_mode(1)
        .custom_flags(0x00200000 | if directory { 0x02000000 } else { 0 })
        .open(path)?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & 0x400 != 0 || metadata.is_dir() != directory {
        return Err(io::Error::other(
            "Archive runtime reparse point or unexpected type",
        ));
    }
    Ok(file)
}
fn retain_parents(path: &Path) -> io::Result<Vec<File>> {
    if !path.is_absolute() {
        return Err(io::Error::other("Archive runtime path must be absolute"));
    }
    let mut parents = Vec::new();
    for parent in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(0x00200000 | 0x02000000)
            .open(parent)?;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(
                "Archive runtime ancestor is a reparse point",
            ));
        }
        parents.push(file);
    }
    Ok(parents)
}
fn retain(path: &Path, directory: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000 | if directory { 0x02000000 } else { 0 })
        .open(path)?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & 0x400 != 0 || metadata.is_dir() != directory {
        return Err(io::Error::other(
            "Archive runtime reparse point or unexpected type",
        ));
    }
    Ok(file)
}

pub(super) fn parent_user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(native)?;
    let token = owned(token);
    let mut bytes = 0;
    let _ = unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            None,
            0,
            &mut bytes,
        )
    };
    if bytes == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(std::mem::size_of::<usize>())];
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        )
    }
    .map_err(native)?;
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.map_err(native)?;
    let result = unsafe { text.to_string() }.map_err(io::Error::other);
    unsafe {
        LocalFree(Some(HLOCAL(text.0.cast())));
    }
    result
}

struct Attributes<'a> {
    _storage: Vec<usize>,
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _values: std::marker::PhantomData<&'a ()>,
}
impl<'a> Attributes<'a> {
    fn new() -> io::Result<Self> {
        let mut size = 0;
        let _ = unsafe { InitializeProcThreadAttributeList(None, 3, None, &mut size) };
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 3, None, &mut size) }
            .map_err(native)?;
        Ok(Self {
            _storage: storage,
            list,
            _values: std::marker::PhantomData,
        })
    }
    fn set<T>(&mut self, attribute: u32, values: &'a [T]) -> io::Result<()> {
        unsafe {
            UpdateProcThreadAttribute(
                self.list,
                0,
                attribute as usize,
                Some(values.as_ptr().cast()),
                std::mem::size_of_val(values),
                None,
                None,
            )
        }
        .map_err(native)
    }
}
impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.list);
        }
    }
}

pub(super) struct Process {
    handle: OwnedHandle,
}
impl AsRawHandle for Process {
    fn as_raw_handle(&self) -> RawHandle {
        self.handle.as_raw_handle()
    }
}
impl Process {
    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match unsafe { WaitForSingleObject(HANDLE(self.as_raw_handle()), 0) } {
            WAIT_TIMEOUT => {
                super::windows_resource_pressure::check_worker(HANDLE(self.as_raw_handle()))?;
                Ok(None)
            }
            WAIT_OBJECT_0 => {
                let mut code = 0;
                unsafe { GetExitCodeProcess(HANDLE(self.as_raw_handle()), &mut code) }
                    .map_err(native)?;
                Ok(Some(ExitStatus::from_raw(code)))
            }
            _ => Err(io::Error::last_os_error()),
        }
    }
}
pub(super) struct Worker {
    pub(super) child: Process,
    pub(super) _job: OwnedHandle,
    runtime: Option<Arc<Runtime>>,
    profile: Option<Profile>,
    budget: Option<super::windows_worker_budget::Permit>,
}
enum LaunchKind {
    Lpac,
    #[cfg(test)]
    AppContainerControl,
    #[cfg(test)]
    LpacCapabilityProbe(&'static [&'static str]),
}
impl Worker {
    #[cfg(test)]
    pub(super) fn start_duplex(command: Command, memory: usize) -> io::Result<(Self, File, File)> {
        Self::start_duplex_checked(command, memory, &|| Ok(()))
    }
    #[cfg(test)]
    pub(super) fn start_duplex_checked(
        command: Command,
        memory: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<(Self, File, File)> {
        Self::start_duplex_in(command, Pool::Common, memory, checkpoint)
    }
    pub(super) fn start_duplex_in(
        command: Command,
        pool: Pool,
        memory: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<(Self, File, File)> {
        Self::start_duplex_with_kind(command, pool, memory, checkpoint, LaunchKind::Lpac, None)
    }
    pub(super) fn start_duplex_source(
        command: Command,
        memory: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
        source: &File,
    ) -> io::Result<(Self, File, File)> {
        Self::start_duplex_with_kind(
            command,
            Pool::Common,
            memory,
            checkpoint,
            LaunchKind::Lpac,
            Some(source),
        )
    }
    #[cfg(test)]
    fn start_duplex_for_test(
        command: Command,
        memory: usize,
        lpac: bool,
    ) -> io::Result<(Self, File, File)> {
        Self::start_duplex_with_kind(
            command,
            Pool::Common,
            memory,
            &|| Ok(()),
            if lpac {
                LaunchKind::Lpac
            } else {
                LaunchKind::AppContainerControl
            },
            None,
        )
    }
    fn start_duplex_with_kind(
        command: Command,
        pool: Pool,
        memory: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
        kind: LaunchKind,
        source: Option<&File>,
    ) -> io::Result<(Self, File, File)> {
        checkpoint()?;
        let budget = super::windows_worker_budget::acquire(pool, memory, checkpoint)?;
        let mut profile = Profile::create()?;
        let runtime = shared::runtime(Path::new(command.get_program()), checkpoint)?;
        checkpoint()?;
        let job = super::windows_preview_worker::job(memory)?;
        let (parent_read, child_write) = pipe()?;
        let (child_read, parent_write) = pipe()?;
        // stderr is a distinct pipe whose parent reader is immediately closed.
        let (stderr_read, stderr_write) = pipe()?;
        drop(stderr_read);
        #[cfg(test)]
        let capability_probe = if let LaunchKind::LpacCapabilityProbe(names) = &kind {
            Some(capability_probe::Capabilities::new(names)?)
        } else {
            None
        };
        let caps = SECURITY_CAPABILITIES {
            AppContainerSid: profile.sid,
            ..Default::default()
        };
        #[cfg(test)]
        let caps = {
            let mut caps = caps;
            if let Some(probe) = &capability_probe {
                probe.apply(&mut caps);
            }
            caps
        };
        let policy = match kind {
            LaunchKind::Lpac => 1u32,
            #[cfg(test)]
            LaunchKind::AppContainerControl => 0u32,
            #[cfg(test)]
            LaunchKind::LpacCapabilityProbe(_) => 1u32,
        };
        let executable = runtime.root.join("worker.exe");
        // Source is already opened read-only and retained by the parent. This
        // explicit extra handle grants no pathname access or writable object.
        let source = source
            .map(|file| {
                unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(file.as_raw_handle()) }
                    .try_clone_to_owned()
            })
            .transpose()?;
        let app = wide(&executable);
        let mut line = quote(executable.as_os_str());
        for argument in command.get_args() {
            // A path given as `path_text`'s text reaches the worker decoded. The command
            // line ends at its first NUL: a NUL left over would pass a shorter path.
            let argument = crate::utils::path_text::decoded(Path::new(argument));
            if argument.as_os_str().encode_wide().any(|unit| unit == 0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Worker argument holds a NUL",
                ));
            }
            line.push(32);
            line.extend(quote(argument.as_os_str()));
        }
        if let Some(source) = &source {
            line.extend(
                wide(format!(
                    " --source-handle {}",
                    source.as_raw_handle() as usize
                ))
                .into_iter()
                .take_while(|unit| *unit != 0),
            );
        }
        line.push(0);
        let cwd = wide(&runtime.root);
        // No inherited environment: Windows loader resources only.
        let mut system = [0u16; 32768];
        let length = unsafe {
            windows::Win32::System::SystemInformation::GetWindowsDirectoryW(Some(&mut system))
        } as usize;
        if length == 0 || length >= system.len() {
            return Err(io::Error::last_os_error());
        }
        let root = String::from_utf16(&system[..length]).map_err(io::Error::other)?;
        // AppContainer creation requires LOCALAPPDATA to route its environment.
        // This names a directory; it grants no access to the parent's files.
        let local = unsafe {
            windows::Win32::UI::Shell::SHGetKnownFolderPath(
                &windows::Win32::UI::Shell::FOLDERID_LocalAppData,
                windows::Win32::UI::Shell::KF_FLAG_DEFAULT,
                None,
            )
        }
        .map_err(native)?;
        let local_text = unsafe { local.to_string() }.map_err(io::Error::other);
        unsafe {
            windows::Win32::System::Com::CoTaskMemFree(Some(local.0.cast()));
        }
        let environment = wide(format!(
            "LOCALAPPDATA={}\0SystemRoot={root}\0WINDIR={root}\0",
            local_text?
        ));
        // No callbacks or environment discovery while handles are inheritable.
        checkpoint()?;
        let mut child_handles = vec![child_read, child_write, stderr_write];
        if let Some(source) = source {
            child_handles.push(source);
        }
        let inherited = super::windows_process_launch::InheritedHandles::new(child_handles)?;
        let handles = inherited.raw();
        let mut attributes = Attributes::new()?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            std::slice::from_ref(&caps),
        )?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            std::slice::from_ref(&policy),
        )?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = std::mem::size_of_val(&start) as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput = handles[0];
        start.StartupInfo.hStdOutput = handles[1];
        start.StartupInfo.hStdError = handles[2];
        start.lpAttributeList = attributes.list;
        let mut info = PROCESS_INFORMATION::default();
        let created = unsafe {
            CreateProcessW(
                PCWSTR(app.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                Some(environment.as_ptr().cast()),
                PCWSTR(cwd.as_ptr()),
                &start.StartupInfo,
                &mut info,
            )
        };
        profile.identity.running = created.is_ok();
        created.map_err(|error| io::Error::other(format!("LPAC CreateProcess: {error}")))?;
        drop(attributes); // Attribute values and SID remain alive until this point.
        drop(inherited); // Close child endpoints before releasing the shared lock.
        let thread = owned(info.hThread);
        let mut worker = Self {
            child: Process {
                handle: owned(info.hProcess),
            },
            _job: job,
            runtime: Some(runtime),
            profile: Some(profile),
            budget: Some(budget),
        };
        super::windows_worker_budget::attach(pool, HANDLE(worker.child.as_raw_handle()))?;
        unsafe {
            AssignProcessToJobObject(
                HANDLE(worker._job.as_raw_handle()),
                HANDLE(worker.child.as_raw_handle()),
            )
        }
        .map_err(native)?;
        checkpoint()?;
        // The initial thread is still suspended. Remove the bootstrap profile
        // before any untrusted code can populate its filesystem or registry.
        worker
            .profile
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing LPAC identity"))?
            .remove_before_execution()?;
        if unsafe { ResumeThread(HANDLE(thread.as_raw_handle())) } == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        let mut input = File::from(parent_write);
        input.write_all(&[0xA7])?;
        // Keep mut binding local to ensure failure always executes Worker::drop.
        let _ = &mut worker;
        Ok((worker, File::from(parent_read), input))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let handle = HANDLE(self.child.as_raw_handle());
        let _ = unsafe { TerminateProcess(handle, 1) };
        if unsafe { WaitForSingleObject(handle, 1000) } != WAIT_OBJECT_0 {
            let runtime = self.runtime.take();
            if let Some(runtime) = &runtime {
                log::warn!(
                    "Archive sandbox termination delayed: PID {}, retaining private runtime at {}",
                    unsafe { GetProcessId(handle) },
                    runtime.root.display()
                );
            }
            if let Some(budget) = self.budget.take() {
                super::windows_worker_budget::retain_until_exit(handle, budget, move || {
                    drop(runtime)
                });
            } else {
                std::mem::forget(runtime);
            }
        } else {
            if let Some(profile) = &mut self.profile {
                profile.identity.running = false;
            }
            drop(self.runtime.take());
        }
    }
}
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    unsafe { CreatePipe(&mut read, &mut write, None, 2 * 1024 * 1024) }.map_err(native)?;
    Ok((owned(read), owned(write)))
}
fn quote(argument: &OsStr) -> Vec<u16> {
    let mut result = vec![34];
    let mut slashes = 0;
    for character in argument.encode_wide() {
        if character == 92 {
            slashes += 1;
            continue;
        }
        result.extend(std::iter::repeat_n(
            92,
            if character == 34 {
                slashes * 2 + 1
            } else {
                slashes
            },
        ));
        slashes = 0;
        result.push(character);
    }
    result.extend(std::iter::repeat_n(92, slashes * 2));
    result.push(34);
    result
}

#[cfg(test)]
#[path = "windows_worker_sandbox/tests/cache_proof_tests.rs"]
mod cache_proof_tests;
#[cfg(test)]
#[path = "windows_worker_sandbox/tests/capability_probe.rs"]
mod capability_probe;
#[cfg(test)]
#[path = "windows_worker_sandbox/tests/security_tests.rs"]
mod security_tests;

#[cfg(test)]
thread_local! {
    /// The identities of the workers this thread starts, apart from those of other tests.
    static OWN_RESERVE: std::cell::Cell<Option<&'static identities::Reserve>> = const { std::cell::Cell::new(None) };
    static HANDLE_TRANSITION_HOOK: std::cell::RefCell<Option<HandleTransitionHook>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
type HandleTransitionHook = Box<dyn FnOnce(&Path, &File)>;

#[cfg(test)]
#[path = "windows_worker_sandbox/tests/identity_tests.rs"]
mod identity_tests;
#[cfg(test)]
#[path = "windows_worker_sandbox/tests/object_identity_tests.rs"]
mod object_identity_tests;

/// Once per run, removes the runtime copies a crash or a forced stop left behind.
/// A copy whose executable is still running (another Oxyde) cannot be deleted
/// and stays; nothing else is touched.
fn sweep_stale_runtimes(temporary: &std::path::Path) {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        let Ok(entries) = std::fs::read_dir(temporary) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let stale = entry
                .file_name()
                .to_string_lossy()
                .starts_with("oxyde-archive-lpac-")
                && entry
                    .file_type()
                    .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink())
                && entry
                    .metadata()
                    .is_ok_and(|metadata| metadata.file_attributes() & 0x400 == 0);
            if !stale {
                continue;
            }
            let binary = path.join("worker.exe");
            let released = match std::fs::remove_file(&binary) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
            if released {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    });
}
