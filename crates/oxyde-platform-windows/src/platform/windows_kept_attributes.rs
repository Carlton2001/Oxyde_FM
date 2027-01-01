//! What a rewritten file keeps of the one it replaces, as if it had been written in place.
//! Everything goes through the handles. What the system refuses is logged and left: on a share
//! that only lets its users write, a file takes the rights of its folder.
use std::{
    fs::File,
    io::{self, Read},
    os::windows::io::AsRawHandle,
};
use windows::Win32::Foundation::{
    ERROR_HANDLE_EOF, ERROR_MORE_DATA, GENERIC_READ, GENERIC_WRITE, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    FileBasicInfo, FileStreamInfo, GetFileInformationByHandleEx, SetFileInformationByHandle,
    DELETE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
    FILE_ATTRIBUTE_SYSTEM, FILE_BASIC_INFO, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES,
};

/// The Internet mark is not one of them: its caller checks it, then gives it.
pub(super) fn keep(original: &File, rewritten: &File) {
    let told = |what: &str, result: io::Result<()>| {
        if let Err(error) = result {
            log::warn!("{what} of the file replaced not kept: {error}");
        }
    };
    told("Streams", streams(original, rewritten));
    told("Attributes", attributes(original, rewritten));
    told(
        "Access rights",
        super::windows_inherited_rights::copy(original, rewritten),
    );
}

fn attributes(original: &File, rewritten: &File) -> io::Result<()> {
    const SIZE: u32 = size_of::<FILE_BASIC_INFO>() as u32;
    let read = |file: &File| -> io::Result<FILE_BASIC_INFO> {
        let mut info = FILE_BASIC_INFO::default();
        unsafe {
            GetFileInformationByHandleEx(
                HANDLE(file.as_raw_handle()),
                FileBasicInfo,
                (&raw mut info).cast(),
                SIZE,
            )
        }?;
        Ok(info)
    };
    let kept =
        FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED.0;
    let (before, now) = (read(original)?, read(rewritten)?);
    let wanted = (now.FileAttributes & !kept) | (before.FileAttributes & kept);
    let info = FILE_BASIC_INFO {
        CreationTime: before.CreationTime,
        // None would mean no change.
        FileAttributes: match wanted {
            0 => FILE_ATTRIBUTE_NORMAL.0,
            wanted => wanted,
        },
        ..Default::default()
    };
    let access = FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0;
    let rewritten = super::windows_no_reparse::reopen(rewritten, access, 7)?;
    unsafe {
        SetFileInformationByHandle(
            HANDLE(rewritten.as_raw_handle()),
            FileBasicInfo,
            (&raw const info).cast(),
            SIZE,
        )
    }?;
    Ok(())
}

fn streams(original: &File, rewritten: &File) -> io::Result<()> {
    use super::windows_archive_security::has_named_streams;
    if !has_named_streams(original)? || !has_named_streams(rewritten)? {
        return Ok(());
    }
    let mut failure = None;
    for name in stream_names(original)? {
        let copied = super::windows_no_reparse::open_stream(original, &name, GENERIC_READ.0, 1)
            .and_then(|from| copy_stream(from, rewritten, &name));
        if let Err(error) = copied {
            failure.get_or_insert(error);
        }
    }
    failure.map_or(Ok(()), Err)
}

/// Gives `rewritten` the stream `name`, whole or not at all.
fn copy_stream(mut from: impl Read, rewritten: &File, name: &[u16]) -> io::Result<()> {
    use super::windows_no_reparse::open_stream;
    // FILE_OPEN_IF.
    let mut to = open_stream(rewritten, name, GENERIC_WRITE.0, 3)?;
    let copied = io::copy(&mut from, &mut to).and_then(|_| to.sync_all());
    drop(to);
    copied.inspect_err(|_| {
        // FILE_OPEN. A cut stream would pass for the user's.
        let removed = open_stream(rewritten, name, DELETE.0, 1)
            .and_then(|cut| super::windows_file_moves::remove(&cut));
        if let Err(error) = removed {
            log::warn!("A stream cut short stays: {error}");
        }
    })
}

/// As the system gives them, `:name:$DATA`.
fn stream_names(file: &File) -> io::Result<Vec<Vec<u16>>> {
    // FILE_STREAM_INFO: NextEntryOffset, StreamNameLength, StreamSize, StreamAllocationSize,
    // StreamName.
    const HEADER: usize = 24;
    let mut buffer = vec![0u64; 512];
    loop {
        let read = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(file.as_raw_handle()),
                FileStreamInfo,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
            )
        };
        match read {
            Ok(()) => break,
            // As many streams as a file may have hold in far less.
            Err(error)
                if error.code() == ERROR_MORE_DATA.to_hresult() && buffer.len() < 1 << 20 =>
            {
                buffer = vec![0u64; buffer.len() * 4];
            }
            Err(error) if error.code() == ERROR_HANDLE_EOF.to_hresult() => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        }
    }
    let bytes: Vec<u8> = buffer.iter().flat_map(|word| word.to_le_bytes()).collect();
    let number = |at: usize| -> Option<usize> {
        let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(bytes)).ok()
    };
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut names = Vec::new();
    let mut at = 0;
    loop {
        let next = number(at).ok_or_else(invalid)?;
        let length = number(at + 4).ok_or_else(invalid)?;
        let name = bytes
            .get(at + HEADER..at + HEADER + length)
            .ok_or_else(invalid)?;
        let name: Vec<u16> = name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        let text = String::from_utf16_lossy(&name);
        if text != "::$DATA" && !text.eq_ignore_ascii_case(":Zone.Identifier:$DATA") {
            names.push(name);
        }
        if next == 0 {
            return Ok(names);
        }
        at += next;
    }
}

#[cfg(test)]
#[path = "windows_kept_attributes/tests/keep.rs"]
mod tests;
