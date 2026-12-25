//! Copy one regular file's bytes and dates into a new output, reading
//! only the source descriptor the selection verified.
use rustix::io::Errno;
use std::{
    fs::{File, FileTimes, Permissions},
    io,
    os::unix::fs::{FileExt, MetadataExt, PermissionsExt},
    path::Path,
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
    let output = super::linux_held::create_file(destination_parent, destination)?;
    created(&output)?;
    // A verification may read what is written before the source's dates are applied. The
    // file is this user's; a volume that refuses only loses the date to a later reset.
    let _ = rustix::fs::fcntl_setfl(&output, rustix::fs::OFlags::NOATIME);
    // Explicit offsets: a held descriptor may already have been read to its end.
    let mut writeback = Writeback::new(destination_parent);
    let size = metadata.len();
    let shared = share_blocks(input, &output, size, progress)?;
    // Shared blocks are not reported written: there may be nothing to read back.
    let mut copied = if shared { size } else { 0 };
    let mut advance = |copied: u64| {
        written(&output, copied.min(size), size);
        writeback.advance(&output, copied);
    };
    if !shared {
        copied = kernel_copy(input, &output, &mut advance, progress)?;
    }
    copy_remaining(input, &output, &mut copied, &mut advance, progress)?;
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
    output.set_times(
        FileTimes::new()
            .set_accessed(metadata.accessed()?)
            .set_modified(metadata.modified()?),
    )?;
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

/// Lets the kernel copy without user-space buffers, sharing blocks where it still can.
/// Returns the bytes copied before the end or a file system that refuses.
fn kernel_copy(
    input: &File,
    output: &File,
    advance: &mut dyn FnMut(u64),
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let chunk = if input.metadata()?.len() > KERNEL_CHUNK as u64
        && super::linux_file_names::on_network(output)
    {
        SERVER_CHUNK
    } else {
        KERNEL_CHUNK
    };
    let mut copied = 0;
    loop {
        progress(copied)?;
        let (mut from, mut to) = (copied, copied);
        match rustix::fs::copy_file_range(input, Some(&mut from), output, Some(&mut to), chunk) {
            Ok(0) => return Ok(copied),
            Ok(count) => {
                copied += count as u64;
                advance(copied);
            }
            // Other volumes, FUSE mounts such as ntfs-3g, FAT and older kernels.
            Err(Errno::XDEV | Errno::NOSYS | Errno::OPNOTSUPP | Errno::INVAL) => return Ok(copied),
            Err(error) => return Err(error.into()),
        }
    }
}

/// Reads until the actual end, which also covers files whose size reads as zero.
fn copy_remaining(
    input: &File,
    output: &File,
    copied: &mut u64,
    advance: &mut dyn FnMut(u64),
    progress: &mut dyn FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut buffer = vec![0_u8; BUFFER];
    loop {
        progress(*copied)?;
        let count = match input.read_at(&mut buffer, *copied) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if count == 0 {
            return Ok(());
        }
        output.write_all_at(&buffer[..count], *copied)?;
        *copied += count as u64;
        advance(*copied);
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
    set_mode(directory, mode(metadata, &directory.metadata()?) | 0o700)?;
    directory.set_times(
        FileTimes::new()
            .set_accessed(metadata.accessed()?)
            .set_modified(metadata.modified()?),
    )?;
    extended
}

/// FAT and exFAT refuse setuid, setgid and sticky bits with `EPERM`, and keep no other
/// bit: the copy goes on without them, as file managers copy to such volumes. A mount
/// with no modes at all, such as GVfs's FUSE view of a network share, answers
/// `EOPNOTSUPP`: the file keeps the mode the mount gives.
fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    match file.set_permissions(Permissions::from_mode(mode)) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied && mode & 0o7000 != 0 => {
            file.set_permissions(Permissions::from_mode(mode & 0o777))
        }
        Err(error) if error.raw_os_error() == Some(Errno::OPNOTSUPP.raw_os_error()) => Ok(()),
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
