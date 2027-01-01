//! Copy one regular file's bytes and dates into a new output, reading
//! only the source descriptor the selection verified.
use super::linux_gio::whole_files;
use rustix::io::Errno;
use std::{
    collections::BTreeMap,
    fs::{File, FileTimes, Permissions},
    io,
    os::unix::fs::{FileExt, MetadataExt, PermissionsExt},
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// One kernel copy request: short enough to keep pause and cancel responsive, and for a
/// verification that follows to find the bytes still in the processor's cache.
const KERNEL_CHUNK: usize = 4 * 1024 * 1024;
/// The same between two files of a share, whose server copies: each request is a round trip.
const SERVER_CHUNK: usize = 16 * 1024 * 1024;
const BUFFER: usize = 256 * 1024;
/// Written bytes after which a solid-state disk starts writing them, without waiting: the
/// final flush only waits for the last ones.
const SOLID_WINDOW: u64 = 8 * 1024 * 1024;
/// Written bytes after which the previous window must reach any other device.
const WRITEBACK_WINDOW: u64 = 16 * 1024 * 1024;
const SET_ID: u32 = 0o6000;
/// Refusals of a volume this far apart are told as those of two operations.
const SAME_OPERATION: Duration = Duration::from_secs(60);

/// Sends written pages to the device as the copy goes. One that is not solid-state (USB
/// keys, hard disks, shares) keeps at most two windows of dirty pages, so progress follows
/// it instead of the page cache and the final flush stays short; waiting on a fast SSD
/// would cost more than it shows.
struct Writeback<'a> {
    destination_parent: &'a File,
    /// Decided when the first window fills: a smaller file never asks for the device.
    solid: Option<bool>,
    started: u64,
    waited: u64,
}

impl<'a> Writeback<'a> {
    fn new(destination_parent: &'a File) -> Self {
        Self {
            destination_parent,
            solid: None,
            started: 0,
            waited: 0,
        }
    }

    fn solid(&mut self) -> bool {
        use std::os::fd::AsRawFd;
        *self.solid.get_or_insert_with(|| {
            std::fs::read_link(format!(
                "/proc/self/fd/{}",
                self.destination_parent.as_raw_fd()
            ))
            .map_or(true, |folder| super::platform().volumes().is_ssd(&folder))
        })
    }

    fn advance(&mut self, output: &File, copied: u64) {
        use std::os::fd::AsRawFd;
        if copied < self.started + SOLID_WINDOW {
            return;
        }
        let solid = self.solid();
        if !solid && copied < self.started + WRITEBACK_WINDOW {
            return;
        }
        let range = |from: u64, to: u64, flags: u32| {
            // A length of zero would mean "to the end of the file".
            if to <= from {
                return;
            }
            // Best effort: a file system without support is flushed by `sync_all` anyway.
            // SAFETY: plain system call on a descriptor this function borrows.
            unsafe {
                libc::sync_file_range(output.as_raw_fd(), from as i64, (to - from) as i64, flags)
            };
        };
        if !solid {
            range(
                self.waited,
                self.started,
                libc::SYNC_FILE_RANGE_WAIT_BEFORE
                    | libc::SYNC_FILE_RANGE_WRITE
                    | libc::SYNC_FILE_RANGE_WAIT_AFTER,
            );
        }
        range(self.started, copied, libc::SYNC_FILE_RANGE_WRITE);
        self.waited = self.started;
        self.started = copied;
    }
}

enum Output {
    /// With the source's content: a phone took it in one piece.
    Whole(File),
    Empty(File),
}

fn create(
    source: &Path,
    input: &File,
    destination_parent: &File,
    destination: &Path,
    size: u64,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<Output> {
    let mut send = |no_parts| {
        let progress = &mut |sent: u64| progress(sent.min(size));
        whole_files::send(source, input, destination, size, no_parts, progress)
    };
    if let Some(output) = send(false)? {
        return Ok(Output::Whole(output));
    }
    let created = super::linux_held::create_file(destination_parent, destination);
    if created
        .as_ref()
        .is_err_and(|error| error.raw_os_error() == Some(Errno::OPNOTSUPP.raw_os_error()))
    {
        if let Some(output) = send(true)? {
            return Ok(Output::Whole(output));
        }
        progress(0)?;
    }
    created.map(Output::Empty)
}

pub(super) fn copy(
    source: &Path,
    destination: &Path,
    held_source: Option<&File>,
    destination_parent: &File,
    created: &mut dyn FnMut(&File) -> io::Result<()>,
    written: &mut dyn FnMut(&File, u64, u64),
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<super::Transferred> {
    let opened;
    let input = match held_source {
        Some(file) => file,
        None => {
            opened = File::open(source)?;
            &opened
        }
    };
    let metadata = input.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Copy source is not an ordinary file"));
    }
    let size = metadata.len();
    progress(0)?;
    let output = match create(
        source,
        input,
        destination_parent,
        destination,
        size,
        progress,
    )? {
        Output::Whole(output) => {
            created(&output)?;
            written(&output, size, size);
            // Stopped meanwhile, the file still arrived: it is removed.
            progress(size)?;
            return Ok(super::Transferred::Bytes);
        }
        Output::Empty(output) => output,
    };
    created(&output)?;
    let brought = whole_files::bring(input);
    let input = brought.as_ref().unwrap_or(input);
    // A verification may read what is written before the source's dates are applied. The
    // file is this user's; a volume that refuses only loses the date to a later reset.
    let _ = rustix::fs::fcntl_setfl(&output, rustix::fs::OFlags::NOATIME);
    // Explicit offsets: a held descriptor may already have been read to its end.
    let mut writeback = Writeback::new(destination_parent);
    let shared = share_blocks(input, &output, size, progress)?;
    // Shared blocks are not reported written: there may be nothing to read back.
    let mut copied = if shared { size } else { 0 };
    let mut advance = |copied: u64| {
        written(&output, copied.min(size), size);
        writeback.advance(&output, copied);
    };
    let mut transfer = Transfer {
        input,
        output: &output,
        by_kernel: !shared,
        chunk: KERNEL_CHUNK,
        advance: &mut advance,
        progress,
    };
    if !shared && keeps_holes(input, &metadata, &output) {
        copied = transfer.around_holes(size)?;
    } else if size > KERNEL_CHUNK as u64 && super::linux_file_names::on_network(&output) {
        transfer.chunk = SERVER_CHUNK;
    }
    // To the actual end: a source may have grown, and some have a size that reads as zero.
    transfer.up_to(u64::MAX, &mut copied)?;
    // A batch flushes each volume once, before ending or removing a moved source.
    if crate::systems::copy_durability::deferred() {
        crate::systems::copy_durability::leave();
    } else {
        let _timer = crate::systems::copy_diagnostics::Timer::start(
            crate::systems::copy_diagnostics::Phase::Flush,
        );
        let _writing =
            crate::systems::copy_stages::enter(crate::systems::copy_stages::CopyStage::Writing);
        output.sync_all()?;
    }
    super::linux_extended_attributes::copy(input, &output, source);
    set_mode(&output, mode(&metadata, &output.metadata()?))?;
    set_dates(&output, &metadata)?;
    Ok(if shared && copied == size {
        super::Transferred::Shared
    } else {
        super::Transferred::Bytes
    })
}

/// Whether `fsync` alone keeps a new file, its name and its new parents: on ext4, XFS and
/// Btrfs, whose log also holds what the file depends on. FAT, exFAT and the NTFS drivers
/// have no such log for it, and a server answers for itself. A descriptor that only locates
/// its folder (`O_PATH`) cannot be flushed.
#[allow(
    clippy::unnecessary_cast,
    reason = "`f_type` is narrower on 32-bit targets"
)]
pub(super) fn flushes_alone(file: &File) -> bool {
    const LOGGED: [i64; 3] = [0xEF53, 0x5846_5342, 0x9123_683E];
    rustix::fs::fstatfs(file).is_ok_and(|status| LOGGED.contains(&(status.f_type as i64)))
        && rustix::fs::fcntl_getfl(file)
            .is_ok_and(|flags| !flags.contains(rustix::fs::OFlags::PATH))
}

/// Shares the whole source's blocks with the output on the volumes that can (Btrfs, XFS):
/// nothing is read nor written.
fn share_blocks(
    input: &File,
    output: &File,
    size: u64,
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<bool> {
    progress(0)?;
    if size == 0 || rustix::fs::ioctl_ficlone(output, input).is_err() {
        return Ok(false);
    }
    progress(size)?;
    Ok(output.metadata()?.len() == size)
}

/// Whether `file` is on a local file system whose change times and holes the kernel keeps
/// by itself: ext2 to ext4, Btrfs, XFS, F2FS, bcachefs, ZFS or tmpfs.
#[allow(
    clippy::unnecessary_cast,
    reason = "`f_type` is narrower on 32-bit targets"
)]
pub(super) fn on_local_file_system(file: &File) -> io::Result<bool> {
    const LOCAL: [i64; 7] = [
        0xEF53,
        0x9123_683E,
        0x5846_5342,
        0xF2F5_2010,
        0xCA45_1A4E,
        0x2FC1_2FC1,
        0x0102_1994,
    ];
    Ok(LOCAL.contains(&(rustix::fs::fstatfs(file)?.f_type as i64)))
}

/// Whether the source has holes, as disk images do, and the output can have the same.
/// Elsewhere they are written as zeros: FAT would write them at once when it is given its
/// length, and nothing compares what comes from a share.
fn keeps_holes(input: &File, source: &std::fs::Metadata, output: &File) -> bool {
    source.blocks().saturating_mul(512) < source.len()
        && [input, output]
            .into_iter()
            .all(|file| on_local_file_system(file).unwrap_or(false))
}

/// The transfer of a source's bytes, at the same offsets in its output.
struct Transfer<'a> {
    input: &'a File,
    output: &'a File,
    /// Until the kernel refuses: other volumes, FUSE mounts such as ntfs-3g, FAT and older
    /// kernels.
    by_kernel: bool,
    chunk: usize,
    advance: &'a mut dyn FnMut(u64),
    progress: &'a mut dyn FnMut(u64) -> io::Result<()>,
}

impl Transfer<'_> {
    /// Copies the first `size` bytes, leaving the source's holes as holes. Returns the
    /// offset reached; a source cut meanwhile gives its new length to the output.
    fn around_holes(&mut self, size: u64) -> io::Result<u64> {
        use rustix::fs::{seek, SeekFrom};
        // From the start: what a hole stands for can be read back like the rest.
        self.output.set_len(size)?;
        let mut copied = 0;
        while copied < size {
            let data = match seek(self.input, SeekFrom::Data(copied)) {
                Ok(data) => data.min(size),
                // Nothing but a hole up to the end.
                Err(Errno::NXIO) => size,
                Err(error) => return Err(error.into()),
            };
            if data > copied {
                copied = data;
                (self.advance)(copied);
                (self.progress)(copied)?;
                continue;
            }
            let end = match seek(self.input, SeekFrom::Hole(copied)) {
                Ok(end) => end.min(size),
                Err(Errno::NXIO) => break,
                Err(error) => return Err(error.into()),
            };
            self.up_to(end, &mut copied)?;
            if copied < end {
                break;
            }
        }
        let length = self.input.metadata()?.len();
        if length < size {
            self.output.set_len(length)?;
        }
        Ok(copied)
    }

    /// Copies from `copied` to `end`, or to the end of the source.
    fn up_to(&mut self, end: u64, copied: &mut u64) -> io::Result<()> {
        if self.by_kernel && self.by_kernel_up_to(end, copied)? {
            return Ok(());
        }
        let left = |copied: u64, most: usize| {
            usize::try_from(end - copied).map_or(most, |left| left.min(most))
        };
        let mut buffer = vec![0_u8; left(*copied, BUFFER)];
        while *copied < end {
            (self.progress)(*copied)?;
            let part = left(*copied, buffer.len());
            let count = match self.input.read_at(&mut buffer[..part], *copied) {
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if count == 0 {
                return Ok(());
            }
            self.output.write_all_at(&buffer[..count], *copied)?;
            *copied += count as u64;
            (self.advance)(*copied);
        }
        Ok(())
    }

    /// Lets the kernel copy without user-space buffers, sharing blocks where it still can.
    /// False where a read must tell what is left: the kernel refuses, or sees the end.
    fn by_kernel_up_to(&mut self, end: u64, copied: &mut u64) -> io::Result<bool> {
        while *copied < end {
            (self.progress)(*copied)?;
            let (mut from, mut to) = (*copied, *copied);
            let part =
                usize::try_from(end - *copied).map_or(self.chunk, |left| left.min(self.chunk));
            match rustix::fs::copy_file_range(
                self.input,
                Some(&mut from),
                self.output,
                Some(&mut to),
                part,
            ) {
                Ok(0) => return Ok(false),
                Ok(count) => {
                    *copied += count as u64;
                    (self.advance)(*copied);
                }
                Err(Errno::INTR) => {}
                // The last four come from FUSE mounts and servers that refuse only this
                // request; where the file itself is refused, the read or the write says so.
                Err(
                    Errno::XDEV
                    | Errno::NOSYS
                    | Errno::OPNOTSUPP
                    | Errno::INVAL
                    | Errno::NOENT
                    | Errno::TXTBSY
                    | Errno::PERM
                    | Errno::ACCESS,
                ) => {
                    self.by_kernel = false;
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(true)
    }
}

/// Attributes of a source directory, keeping read, write and search for the owner:
/// Undo and later transfers must still be able to change its content. The mode
/// comes after the ACL, so the owner's full access applies to both.
pub(super) fn restore_directory(
    directory: &File,
    source: &super::DirectoryAttributes,
) -> io::Result<()> {
    let extended = super::linux_extended_attributes::write(directory, &source.extended);
    let metadata = &source.metadata;
    let mode = match source.mode {
        Some(mode) => mode,
        None => mode(metadata, &directory.metadata()?) | 0o700,
    };
    set_mode(directory, mode)?;
    set_dates(directory, metadata)?;
    extended
}

fn set_dates(file: &File, source: &std::fs::Metadata) -> io::Result<()> {
    let dates = FileTimes::new()
        .set_accessed(source.accessed()?)
        .set_modified(source.modified()?);
    if let Some(error) = crate::utils::file_dates::refused(file, dates)? {
        tell_refused(file, "Dates", &error);
    }
    Ok(())
}

/// Tells the log that the volume of `file` does not keep `what`: for the first file alone,
/// not for each of the thousands an operation may copy there.
fn tell_refused(file: &File, what: &'static str, error: &io::Error) {
    use std::os::fd::AsRawFd;
    let volume = file.metadata().map_or(0, |metadata| metadata.dev());
    if first_refusal(volume, what) {
        let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()));
        let path = path.unwrap_or_default();
        log::warn!(
            "{what} not kept on the volume of {}: {error}",
            path.display()
        );
    }
}

fn first_refusal(volume: u64, what: &'static str) -> bool {
    static LAST: Mutex<BTreeMap<(u64, &str), Instant>> = Mutex::new(BTreeMap::new());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.insert((volume, what), Instant::now())
        .is_none_or(|before| before.elapsed() >= SAME_OPERATION)
}

/// FAT and exFAT refuse setuid, setgid and sticky bits with `EPERM`, and keep no other
/// bit: the copy goes on without them, as file managers copy to such volumes. A mount
/// with no modes at all, such as GVfs's FUSE view of a network share, answers
/// `EOPNOTSUPP`: the file keeps the mode the mount gives, as it does where all files belong
/// to another user.
pub(super) fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    match file.set_permissions(Permissions::from_mode(mode)) {
        Err(error)
            if crate::utils::file_dates::kept_for_owner(file, &error)
                || error.raw_os_error() == Some(Errno::OPNOTSUPP.raw_os_error()) =>
        {
            tell_refused(file, "Mode", &error);
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied && mode & 0o7000 != 0 => {
            file.set_permissions(Permissions::from_mode(mode & 0o777))?;
            tell_refused(file, "Setuid, setgid and sticky bits", &error);
            Ok(())
        }
        result => result,
    }
}

/// The source's mode; setuid and setgid only for a copy with the same owner and group.
fn mode(source: &std::fs::Metadata, output: &std::fs::Metadata) -> u32 {
    let mode = source.mode() & 0o7777;
    if source.uid() == output.uid() && source.gid() == output.gid() {
        mode
    } else {
        mode & !SET_ID
    }
}

#[cfg(test)]
#[path = "linux_file_copy/tests/copy.rs"]
mod tests;

#[cfg(test)]
#[path = "linux_file_copy/tests/flush.rs"]
mod flush_tests;

#[cfg(test)]
#[path = "linux_file_copy/tests/holes.rs"]
mod hole_tests;
