//! Whether a file is a program: its content decides, and its name only for desktop
//! entries. Extensions would lie, and FAT, NTFS or SMB mounts give every file the
//! permission to run.
use super::launcher;
use crate::platform::{Launch, Program, ProgramKind, ProgramStamp, ProgramTerminal, RunBlock};
use rustix::fs::{Access, Mode, OFlags, StatVfsMountFlags};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

/// A longer desktop entry is not one: none is read in part.
const MAX_ENTRY_BYTES: u64 = 64 * 1024;
/// Past it, the file opens as any other.
const DEADLINE: Duration = Duration::from_secs(3);
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const DT_FLAGS_1: u64 = 0x6fff_fffb;
const DF_1_PIE: u64 = 0x0800_0000;

/// A regular file opened to be read, a link followed; never waits on a pipe.
pub(super) fn open(path: &Path) -> Option<File> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = File::from(rustix::fs::open(path, flags, Mode::empty()).ok()?);
    file.metadata().ok()?.is_file().then_some(file)
}

pub(super) fn stamp(metadata: &std::fs::Metadata) -> ProgramStamp {
    ProgramStamp {
        device: metadata.dev(),
        inode: metadata.ino(),
        size: metadata.len(),
        modified: (metadata.mtime(), metadata.mtime_nsec()),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
    }
}

pub(super) fn may_execute(path: &Path) -> bool {
    rustix::fs::access(path, Access::EXEC_OK).is_ok()
}

/// The program at `path`, read on a thread of its own that a silent network mount may
/// keep.
pub(in crate::platform) fn program_at(path: &Path) -> Option<Program> {
    let path = path.to_path_buf();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read_at(&path));
    });
    receiver.recv_timeout(DEADLINE).ok()?
}

/// The programs at `paths`, in their order, one thread reading each folder in turn.
pub(in crate::platform) fn programs_at(paths: Vec<PathBuf>) -> Vec<Option<Program>> {
    programs_read_by(paths, read_at, DEADLINE)
}

/// A file that gives nothing by `deadline` leaves the rest of its folder unread, and the
/// next folders little time: they are likely on the same silent mount.
pub(super) fn programs_read_by(
    paths: Vec<PathBuf>,
    read: fn(&Path) -> Option<Program>,
    deadline: Duration,
) -> Vec<Option<Program>> {
    let mut programs = vec![None; paths.len()];
    let mut folders = BTreeMap::<_, Vec<_>>::new();
    for (index, path) in paths.into_iter().enumerate() {
        let folder = path.parent().map(Path::to_path_buf);
        folders.entry(folder).or_default().push((index, path));
    }
    let mut wait = deadline;
    for files in folders.into_values() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (index, path) in files {
                if sender.send((index, read(&path))).is_err() {
                    return;
                }
            }
        });
        loop {
            match receiver.recv_timeout(wait) {
                Ok((index, program)) => programs[index] = program,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    wait = deadline / 10;
                    break;
                }
            }
        }
    }
    programs
}

/// The program at `path`, however long its mount takes to answer. GVfs locations and the
/// trash hold none, as they hold none to run.
pub(super) fn read_at(path: &Path) -> Option<Program> {
    if super::super::linux_gio::fuse_root().is_some_and(|root| path.starts_with(root))
        || super::super::linux_trash::inside_trash(path)
    {
        return None;
    }
    probe(path)
}

pub(super) fn probe(path: &Path) -> Option<Program> {
    let file = open(path)?;
    let metadata = file.metadata().ok()?;
    let mut head = Vec::new();
    (&file).take(4096).read_to_end(&mut head).ok()?;
    let mut launch = None;
    let (kind, terminal) = if path.extension().is_some_and(|ext| ext == "desktop") {
        let (read, in_terminal) = entry(&file, head, path)?;
        launch = Some(read);
        let terminal = if in_terminal {
            ProgramTerminal::Required
        } else {
            ProgramTerminal::Never
        };
        (ProgramKind::DesktopEntry, terminal)
    } else if head.starts_with(b"\x7fELF") {
        if matches!(head.get(8..11), Some([b'A', b'I', 1 | 2])) {
            (ProgramKind::AppImage, ProgramTerminal::Never)
        } else if Elf::read(&file, &head)?.is_program() {
            (ProgramKind::Binary, ProgramTerminal::Offered)
        } else {
            return None;
        }
    } else if interpreter_line(&head).is_some_and(|line| line.starts_with(b"/")) {
        (ProgramKind::Script, ProgramTerminal::Offered)
    } else {
        return None;
    };

    let mut needs_permission = false;
    let mut blocked = None;
    // A desktop entry is read, not executed.
    if kind != ProgramKind::DesktopEntry {
        let marked = metadata.mode() & 0o111 != 0;
        // As Nautilus: a binary without the permission is no program yet.
        if kind == ProgramKind::Binary && !marked {
            return None;
        }
        let volume = rustix::fs::fstatvfs(&file).ok().map(|volume| volume.f_flag);
        let flagged = |flag| volume.is_some_and(|flags| flags.contains(flag));
        if flagged(StatVfsMountFlags::NOEXEC) {
            blocked = Some(RunBlock::NoExecVolume);
        } else if !may_execute(path) {
            // Only its owner can be given the permission, for themselves alone.
            let own = metadata.uid() == rustix::process::geteuid().as_raw();
            if own && metadata.mode() & 0o100 == 0 && kind != ProgramKind::Binary {
                if flagged(StatVfsMountFlags::RDONLY) {
                    blocked = Some(RunBlock::ReadOnlyVolume);
                } else {
                    needs_permission = true;
                }
            } else if marked {
                blocked = Some(RunBlock::Permission);
            } else {
                // Someone else's file that nothing runs: an ordinary one.
                return None;
            }
        }
    }
    Some(Program {
        kind,
        terminal,
        launch,
        needs_permission,
        blocked,
        stamp: stamp(&metadata),
    })
}

/// What the desktop entry held by `file` starts, and whether in a terminal; `read` holds
/// its first bytes. A byte outside UTF-8 is replaced, in what is shown as in what runs.
fn entry(file: &File, read: Vec<u8>, path: &Path) -> Option<(Launch, bool)> {
    launcher::read(&entry_text(file, read)?, path)
}

/// The address the desktop entry at `path` links to, when it is one to open.
pub(in crate::platform) fn link_at(path: &Path) -> Option<String> {
    launcher::link(&entry_text(&open(path)?, Vec::new())?)
}

fn entry_text(mut file: &File, mut read: Vec<u8>) -> Option<String> {
    let left = MAX_ENTRY_BYTES + 1 - read.len() as u64;
    (&mut file).take(left).read_to_end(&mut read).ok()?;
    if read.len() as u64 > MAX_ENTRY_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&read).into_owned())
}

/// What follows `#!` on the first line, up to a space: the interpreter.
pub(super) fn interpreter_line(head: &[u8]) -> Option<&[u8]> {
    let line = head
        .strip_prefix(b"#!")?
        .split(|&byte| byte == b'\n')
        .next()?;
    let start = line
        .iter()
        .position(|&byte| !matches!(byte, b' ' | b'\t'))?;
    line[start..]
        .split(|&byte| matches!(byte, b' ' | b'\t'))
        .next()
}

/// The parts of an ELF header that tell a program from a library.
pub(super) struct Elf {
    executable: bool,
    position_independent: bool,
    /// The loader it asks for.
    pub(super) interpreter: Option<String>,
}

impl Elf {
    pub(super) fn read(file: &File, head: &[u8]) -> Option<Self> {
        let wide = *head.get(4)? == 2;
        let big = *head.get(5)? == 2;
        let number = |bytes: &[u8], at: usize, size: usize| -> Option<u64> {
            let bytes = bytes.get(at..at.checked_add(size)?)?;
            let add = |value: u64, byte: &u8| value << 8 | u64::from(*byte);
            Some(if big {
                bytes.iter().fold(0, add)
            } else {
                bytes.iter().rev().fold(0, add)
            })
        };
        let kind = number(head, 16, 2)?;
        let (table, entry, count) = if wide {
            (
                number(head, 32, 8)?,
                number(head, 54, 2)?,
                number(head, 56, 2)?,
            )
        } else {
            (
                number(head, 28, 4)?,
                number(head, 42, 2)?,
                number(head, 44, 2)?,
            )
        };
        let mut elf = Self {
            executable: kind == 2,
            position_independent: false,
            interpreter: None,
        };
        // Shared libraries and position-independent programs share the type 3.
        if !elf.executable && kind != 3 {
            return Some(elf);
        }
        let size = usize::try_from(entry.checked_mul(count)?).ok()?;
        let entry = usize::try_from(entry).ok()?;
        if entry < if wide { 56 } else { 32 } || size > 64 * 1024 {
            return Some(elf);
        }
        let mut headers = vec![0; size];
        file.read_exact_at(&mut headers, table).ok()?;
        for header in headers.chunks_exact(entry) {
            let kind = number(header, 0, 4)? as u32;
            if kind != PT_INTERP && kind != PT_DYNAMIC {
                continue;
            }
            let (offset, length) = if wide {
                (number(header, 8, 8)?, number(header, 32, 8)?)
            } else {
                (number(header, 4, 4)?, number(header, 16, 4)?)
            };
            let mut segment = vec![0; length.min(8192) as usize];
            if file.read_exact_at(&mut segment, offset).is_err() {
                continue;
            }
            if kind == PT_INTERP {
                let name = segment.split(|&byte| byte == 0).next()?;
                elf.interpreter = Some(String::from_utf8_lossy(name).into_owned());
            } else {
                let word = if wide { 8 } else { 4 };
                elf.position_independent |= segment.chunks_exact(word * 2).any(|pair| {
                    number(pair, 0, word) == Some(DT_FLAGS_1)
                        && number(pair, word, word).is_some_and(|flags| flags & DF_1_PIE != 0)
                });
            }
        }
        Some(elf)
    }

    fn is_program(&self) -> bool {
        self.executable || self.position_independent || self.interpreter.is_some()
    }
}
