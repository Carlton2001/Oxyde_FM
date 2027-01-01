//! Walk/delete retained objects without reopening a pathname or following links.
//! An item that cannot go is reported, and the rest goes without it.
use std::ffi::{c_void, OsString};
use std::fs::File;
use std::io;
use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryDirectoryFile(
        file: *mut c_void,
        event: *mut c_void,
        apc: *const c_void,
        context: *const c_void,
        status: *mut IoStatusBlock,
        information: *mut c_void,
        length: u32,
        class: u32,
        single: u8,
        pattern: *const c_void,
        restart: u8,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

type Checkpoint<'a> = &'a (dyn Fn() -> io::Result<()> + Sync);
/// Told each item that cannot go; its error ends the removal.
type Refused<'a> = &'a (dyn Fn(&Path, io::Error) -> io::Result<()> + Sync);

struct Directory {
    object: File,
    reader: File,
    names: Names,
    /// Only names what stays: every item is reached through its retained parent.
    path: PathBuf,
    /// Some of what it holds stays, already reported, and so does the folder.
    holds: bool,
    /// The folder holding it, where its removal has to be confirmed.
    parent: Option<File>,
}

impl Directory {
    fn new(object: File, reader: File, path: PathBuf, parent: Option<File>) -> Self {
        Self {
            object,
            reader,
            names: Names::new(WALK_BUFFER),
            path,
            holds: false,
            parent,
        }
    }

    /// Removes the folder once its listing is over. Whether it went.
    fn finish(self, checkpoint: Checkpoint, refused: Refused) -> io::Result<bool> {
        if self.holds {
            return Ok(false);
        }
        drop(self.reader);
        checkpoint()?;
        let removed = match &self.parent {
            Some(parent) => remove_confirmed(parent, &self.path, self.object),
            None => super::windows_file_moves::remove(&self.object),
        };
        match removed {
            Ok(()) => Ok(true),
            Err(error) => refused(&self.path, error).map(|()| false),
        }
    }
}

/// Small: a deletion keeps one buffer per level of the folder being walked.
const WALK_BUFFER: usize = 4 * 1024;

fn directory_reader(parent: &File, leaf: &std::ffi::OsStr) -> io::Result<File> {
    // The mutation handle already denies directory renaming. Reopen only this
    // child of its retained parent for enumeration; reject a newly added link.
    super::windows_no_reparse::open_relative(
        parent,
        leaf,
        true,
        FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
        1,
    )
}

/// The names of one directory handle, read a buffer of entries at a time: on
/// a share, one entry per query costs one round trip per entry.
struct Names {
    buffer: Vec<u32>,
    filled: usize,
    /// The next entry in `buffer`, `None` once it is spent.
    offset: Option<usize>,
    first: bool,
}

impl Names {
    fn new(bytes: usize) -> Self {
        Self {
            buffer: vec![0; bytes.div_ceil(4)],
            filled: 0,
            offset: None,
            first: true,
        }
    }

    fn fill(&mut self, reader: &File) -> io::Result<bool> {
        let mut status = IoStatusBlock {
            status: 0,
            information: 0,
        };
        let capacity = std::mem::size_of_val(self.buffer.as_slice());
        let first = std::mem::replace(&mut self.first, false);
        let result = unsafe {
            NtQueryDirectoryFile(
                reader.as_raw_handle(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                &mut status,
                self.buffer.as_mut_ptr().cast(),
                capacity as u32,
                12,
                0,
                std::ptr::null(),
                first as u8,
            )
        };
        if end_of_listing(result, first) {
            return Ok(false);
        }
        if result < 0 {
            return Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(result) } as i32,
            ));
        }
        let size = status.information;
        if !(12..=capacity).contains(&size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Incomplete directory enumeration",
            ));
        }
        self.filled = size;
        self.offset = Some(0);
        Ok(true)
    }

    fn next(&mut self, reader: &File) -> io::Result<Option<OsString>> {
        let offset = match self.offset {
            Some(offset) => offset,
            None => {
                if !self.fill(reader)? {
                    return Ok(None);
                }
                0
            }
        };
        // Aligned owned storage, bounded by the checked number of returned bytes.
        let bytes =
            unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), self.filled) };
        let entry = &bytes[offset..];
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid directory entry");
        if entry.len() < 12 {
            return Err(invalid());
        }
        let next = u32::from_le_bytes(entry[..4].try_into().unwrap()) as usize;
        let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        if length == 0 || !length.is_multiple_of(2) || length > entry.len() - 12 {
            return Err(invalid());
        }
        // A following entry starts past this name and inside the returned bytes.
        if next != 0 && (next < 12 + length || next >= entry.len()) {
            return Err(invalid());
        }
        let mut wide = entry[12..12 + length]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect::<Vec<_>>();
        // The WebDAV redirector counts a terminating NUL in every name length.
        if wide.last() == Some(&0) {
            wide.pop();
        }
        let name = OsString::from_wide(&wide);
        self.offset = (next != 0).then_some(offset + next);
        Ok(Some(name))
    }
}

/// STATUS_NO_MORE_FILES ends every listing. Redirectors, WinFsp or Dokan
/// answer the first query of an empty folder (without `.` and `..`) with
/// STATUS_NO_SUCH_FILE instead.
fn end_of_listing(status: i32, restart: bool) -> bool {
    const STATUS_NO_MORE_FILES: u32 = 0x8000_0006;
    const STATUS_NO_SUCH_FILE: u32 = 0xC000_000F;
    status as u32 == STATUS_NO_MORE_FILES || (restart && status as u32 == STATUS_NO_SUCH_FILE)
}

/// A directory that is no link, junction nor other reparse object.
fn is_ordinary_directory(file: &File) -> io::Result<bool> {
    let attributes = super::windows_no_reparse::attributes(file)?;
    Ok(attributes & 0x10 != 0 && attributes & 0x400 == 0)
}

pub(super) fn enumerate(
    directory: &File,
    visitor: &mut dyn FnMut(OsString) -> io::Result<()>,
) -> io::Result<()> {
    if !is_ordinary_directory(directory)? {
        return Err(io::Error::other("Source directory is no longer ordinary"));
    }
    let mut names = Names::new(64 * 1024);
    while let Some(name) = names.next(directory)? {
        if name != "." && name != ".." {
            visitor(name)?;
        }
    }
    Ok(())
}

/// A folder loses all it can: `refused` is told the items that stay, one by one, but not
/// the folders that stay because they hold them.
pub(super) fn remove(
    parent: &File,
    path: &Path,
    workers: usize,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<()> {
    let leaf = path
        .file_name()
        .ok_or_else(|| io::Error::other("Deletion path has no file name"))?;
    let selected = open_for_delete(parent, leaf)?;
    let directory = is_ordinary_directory(&selected)?;
    let unsure = super::windows_copy_flush::on_wsl(parent);
    // Do not enumerate a selected junction or symlink, even when it is a directory.
    if !directory {
        checkpoint()?;
        return remove_leaf(parent, leaf, selected, unsure);
    }
    let reader = directory_reader(parent, leaf)?;
    let above = unsure.then(|| parent.try_clone()).transpose()?;
    let root = Directory::new(selected, reader, path.to_path_buf(), above);
    if workers <= 1 {
        return traverse(root, checkpoint, refused).map(|_| ());
    }
    remove_parallel(root, workers, checkpoint, refused)
}

/// Turbo: the calling thread enumerates the selected folder and opens each
/// child itself; first-level subfolders, already retained, are handed to a
/// bounded pool and removed there. The selected folder is removed last.
fn remove_parallel(
    mut root: Directory,
    workers: usize,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<()> {
    let stop = AtomicBool::new(false);
    // A subfolder that stays keeps the selected folder.
    let holds = AtomicBool::new(false);
    let failure = Mutex::new(None::<io::Error>);
    // Workers stop at their next checkpoint after any failure or cancellation.
    let guarded = || {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Deletion stopped",
            ));
        }
        checkpoint()
    };
    let (sender, receiver) = mpsc::sync_channel::<Directory>(workers);
    let receiver = Mutex::new(receiver);
    let worker = || loop {
        let job = receiver.lock().unwrap_or_else(|p| p.into_inner()).recv();
        let Ok(directory) = job else { break };
        if stop.load(Ordering::Relaxed) {
            continue; // Release the queued handles undeleted.
        }
        match traverse(directory, &guarded, refused) {
            Ok(true) => {}
            Ok(false) => holds.store(true, Ordering::Relaxed),
            Err(error) => {
                stop.store(true, Ordering::Relaxed);
                failure
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get_or_insert(error);
            }
        }
    };
    let result = std::thread::scope(|scope| {
        // Workers start with the subfolders they take: deleting many folders
        // that hold only files starts no thread.
        let mut started = 0;
        let result = (|| -> io::Result<()> {
            loop {
                match next_child(&mut root, &guarded, refused)? {
                    Step::Enter(child) => {
                        if started < workers {
                            scope.spawn(worker);
                            started += 1;
                        }
                        sender
                            .send(child)
                            .map_err(|_| io::Error::other("Deletion workers stopped"))?;
                    }
                    Step::Next => {}
                    Step::End => return Ok(()),
                }
            }
        })();
        if result.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        drop(sender);
        result
    });
    // Every worker has finished: report its first failure before the caller's.
    if let Some(error) = failure.into_inner().unwrap_or_else(|p| p.into_inner()) {
        if !matches!(&result, Err(own) if own.kind() != io::ErrorKind::Interrupted) {
            return Err(error);
        }
    }
    result?;
    root.holds |= holds.into_inner();
    root.finish(checkpoint, refused).map(|_| ())
}

/// Removes a file or a link opened as `name` in its retained parent, whose server may be
/// `unsure`.
fn remove_leaf(parent: &File, name: &std::ffi::OsStr, file: File, unsure: bool) -> io::Result<()> {
    if unsure {
        return remove_confirmed(parent, Path::new(name), file);
    }
    super::windows_file_moves::remove(&file)
}

fn remove_confirmed(parent: &File, path: &Path, object: File) -> io::Result<()> {
    let identity = super::windows_archive_source::identity(&object)?;
    super::windows_file_moves::remove(&object)?;
    drop(object);
    super::windows_archive_source::confirm_removal(parent, path, identity)
}

fn open_for_delete(parent: &File, leaf: &std::ffi::OsStr) -> io::Result<File> {
    super::windows_no_reparse::open_entry(
        parent,
        leaf,
        DELETE.0 | FILE_READ_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0,
    )
}

enum Step {
    Enter(Directory),
    /// The child went, or was reported.
    Next,
    End,
}

/// Next child of `directory`: a file or a link is removed in place, an ordinary subfolder
/// is opened, retained and returned. The directory itself is left in place.
fn next_child(
    directory: &mut Directory,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<Step> {
    checkpoint()?;
    let name = match directory.names.next(&directory.reader) {
        Ok(Some(name)) if name == "." || name == ".." => return Ok(Step::Next),
        Ok(Some(name)) => name,
        Ok(None) => return Ok(Step::End),
        Err(error) => {
            refused(&directory.path, error)?;
            directory.holds = true;
            return Ok(Step::End);
        }
    };
    checkpoint()?;
    let removed = match open_for_delete(&directory.object, &name) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Step::Next),
        Err(error) => Err(error),
        Ok(child) => match is_ordinary_directory(&child) {
            Err(error) => Err(error),
            Ok(true) => match directory_reader(&directory.object, &name) {
                Ok(reader) => {
                    let path = directory.path.join(&name);
                    let above = &directory.parent;
                    let above = above.is_some().then(|| directory.object.try_clone());
                    let child = Directory::new(child, reader, path, above.transpose()?);
                    return Ok(Step::Enter(child));
                }
                Err(error) => Err(error),
            },
            Ok(false) => {
                checkpoint()?;
                remove_leaf(&directory.object, &name, child, directory.parent.is_some())
            }
        },
    };
    if let Err(error) = removed {
        refused(&directory.path.join(&name), error)?;
        directory.holds = true;
    }
    Ok(Step::Next)
}

/// Whether `root` itself went: a folder stays with the items it still holds.
fn traverse(root: Directory, checkpoint: Checkpoint, refused: Refused) -> io::Result<bool> {
    let mut stack = vec![root];
    // Stack space, buffers and handles scale with depth, not with the number
    // of children. No Rust recursion on untrusted trees.
    loop {
        let directory = stack.last_mut().expect("a folder");
        match next_child(directory, checkpoint, refused)? {
            Step::Enter(child) => stack.push(child),
            Step::Next => {}
            Step::End => {
                let done = stack.pop().expect("a folder");
                let gone = done.finish(checkpoint, refused)?;
                let Some(parent) = stack.last_mut() else {
                    return Ok(gone);
                };
                parent.holds |= !gone;
            }
        }
    }
}

#[cfg(test)]
#[path = "windows_file_tree/tests/listing_end.rs"]
mod tests;

#[cfg(test)]
#[path = "windows_file_tree/tests/listing.rs"]
mod listing_tests;
