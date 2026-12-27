//! Opening a path that must be an ordinary file, without blocking on a named pipe.
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Opens `path` for reading and refuses anything but a regular file. On Unix the open
/// does not wait: a FIFO without a writer would otherwise block it for ever.
pub fn open_regular(path: &Path) -> io::Result<File> {
    open(path, OpenOptions::new().read(true))
}

/// The same to ask which file it is, not what it holds. On Windows it then opens at once: an
/// antivirus checks a file opened for reading, and a program keeping it for itself refuses it.
pub fn open_to_identify(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.access_mode(0x80); // FILE_READ_ATTRIBUTES
    }
    open(path, &mut options)
}

fn open(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Not a regular file"));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regular_file_opens_and_a_directory_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.txt");
        std::fs::write(&file, b"x").unwrap();
        for open in [open_regular, open_to_identify] {
            assert!(open(&file).is_ok());
            assert!(open(temp.path()).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_kept_by_a_program_can_still_be_identified() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.txt");
        std::fs::write(&path, b"x").unwrap();
        let kept = OpenOptions::new().read(true).share_mode(0).open(&path);
        assert!(kept.is_ok());
        assert!(open_regular(&path).is_err());
        assert!(open_to_identify(&path).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_named_pipe_without_writer_is_refused_instead_of_blocking() {
        let temp = tempfile::tempdir().unwrap();
        let pipe = temp.path().join("p");
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(open_regular(&pipe).is_err());
        assert!(open_to_identify(&pipe).is_err());
    }
}
