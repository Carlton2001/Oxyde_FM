//! MP4 and QuickTime videos to be shown mirrored, as the short ones an iPhone's front camera
//! takes with a photo. Media Foundation turns a video as its file asks, but ignores what asks
//! for a mirror too: it would show a video filmed upright lying. It is given the turn alone,
//! in place of what the file says; whoever shows the pictures mirrors them, left to right.
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use windows::core::{implement, w, Interface, Ref, Result, HRESULT};
use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, STG_E_ACCESSDENIED, STG_E_READFAULT};
use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFByteStream, MFCreateMFByteStreamOnStream, MF_BYTESTREAM_CONTENT_TYPE,
};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM,
    STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};

/// Beyond, the file is not what it seems.
const MOST_BOXES: usize = 256;
/// Where the file says how to show its pictures: nine numbers, of which `a b u c d v` turn
/// and mirror.
type Matrix = [u8; 24];
const ONE: i32 = 1 << 16;

/// The source to read in place of the file at `path`, if its video is to be mirrored.
pub(super) fn open(path: &Path) -> Option<IMFByteStream> {
    let file = File::open(path).ok()?;
    let (at, turn) = turn_alone(&file).ok()??;
    let size = file.metadata().ok()?.len();
    let stream: IStream = Turned {
        file: Mutex::new((file, 0)),
        size,
        at,
        turn,
    }
    .into();
    let source = unsafe { MFCreateMFByteStreamOnStream(&stream) }.ok()?;
    // Without a name, what the file is would be unknown.
    let attributes: IMFAttributes = source.cast().ok()?;
    unsafe { attributes.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("video/mp4")) }.ok()?;
    Some(source)
}

/// Whether Windows would show the video at `path` otherwise than it asks.
pub(super) fn is_mirrored(path: &Path) -> bool {
    File::open(path).is_ok_and(|file| matches!(turn_alone(&file), Ok(Some(_))))
}

/// What describes a video is close together: read at once, it costs a share one request.
struct Index<'a> {
    file: BufReader<&'a File>,
    position: u64,
}

/// A box of the file: its kind, and where what it holds starts and ends.
struct Part {
    kind: [u8; 4],
    start: u64,
    end: u64,
}

impl Index<'_> {
    fn read<const LENGTH: usize>(&mut self, at: u64) -> io::Result<[u8; LENGTH]> {
        self.file.seek_relative(at as i64 - self.position as i64)?;
        self.position = at;
        let mut bytes = [0; LENGTH];
        self.file.read_exact(&mut bytes)?;
        self.position += LENGTH as u64;
        Ok(bytes)
    }

    fn parts(&mut self, mut start: u64, end: u64) -> io::Result<Vec<Part>> {
        let mut found = Vec::new();
        while start + 8 <= end && found.len() < MOST_BOXES {
            let [a, b, c, d, kind @ ..] = self.read::<8>(start)?;
            let (length, header) = match u32::from_be_bytes([a, b, c, d]) {
                0 => (end - start, 8),
                1 => (u64::from_be_bytes(self.read(start + 8)?), 16),
                length => (u64::from(length), 8),
            };
            let next = start.checked_add(length).filter(|next| *next <= end);
            let Some(next) = next.filter(|_| length >= header) else {
                break;
            };
            found.push(Part {
                kind,
                start: start + header,
                end: next,
            });
            start = next;
        }
        Ok(found)
    }

    fn inside(&mut self, part: &Part, kind: &[u8; 4]) -> io::Result<Option<Part>> {
        let parts = self.parts(part.start, part.end)?;
        Ok(parts.into_iter().find(|part| part.kind == *kind))
    }

    fn is_video(&mut self, track: &Part) -> io::Result<bool> {
        let Some(media) = self.inside(track, b"mdia")? else {
            return Ok(false);
        };
        let Some(handler) = self.inside(&media, b"hdlr")? else {
            return Ok(false);
        };
        Ok(self.read(handler.start + 8)? == *b"vide")
    }
}

/// Where the matrix of the video is, and what to read there instead.
fn turn_alone(file: &File) -> io::Result<Option<(u64, Matrix)>> {
    let mut index = Index {
        file: BufReader::with_capacity(16 * 1024, file),
        position: 0,
    };
    let [_, _, _, _, kind @ ..] = index.read::<8>(0)?;
    if !matches!(
        &kind,
        b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip"
    ) {
        return Ok(None);
    }
    let whole = Part {
        kind: *b"file",
        start: 0,
        end: file.metadata()?.len(),
    };
    let Some(film) = index.inside(&whole, b"moov")? else {
        return Ok(None);
    };
    for track in index.parts(film.start, film.end)? {
        if track.kind != *b"trak" || !index.is_video(&track)? {
            continue;
        }
        let Some(header) = index.inside(&track, b"tkhd")? else {
            return Ok(None);
        };
        let [version] = index.read(header.start)?;
        let at = header.start + if version == 1 { 52 } else { 40 };
        return Ok(mirrored(index.read(at)?).map(|turn| (at, turn)));
    }
    Ok(None)
}

/// The turn that remains of a matrix once what it shows is mirrored, left to right. None for
/// one that does not mirror, or does more than turn by quarters.
fn mirrored(mut matrix: Matrix) -> Option<Matrix> {
    let number = |matrix: &Matrix, at: usize| {
        let bytes = &matrix[4 * at..4 * at + 4];
        i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    };
    let [a, b, c, d] = [0, 1, 3, 4].map(|at| number(&matrix, at));
    let quarters = matches!((a, b, c, d), (0, _, _, 0) | (_, 0, 0, _))
        && [a, b, c, d].iter().all(|one| [0, ONE, -ONE].contains(one));
    if !quarters || i64::from(a) * i64::from(d) - i64::from(b) * i64::from(c) >= 0 {
        return None;
    }
    matrix[0..4].copy_from_slice(&(-a).to_be_bytes());
    matrix[12..16].copy_from_slice(&(-c).to_be_bytes());
    Some(matrix)
}

/// The file, with `turn` at its place.
#[implement(IStream)]
struct Turned {
    /// With where it is read from.
    file: Mutex<(File, u64)>,
    size: u64,
    at: u64,
    turn: Matrix,
}

impl Turned {
    fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut file = self.file.lock().unwrap_or_else(|lock| lock.into_inner());
        let (file, position) = &mut *file;
        file.seek(SeekFrom::Start(*position))?;
        let mut read = 0;
        while read < bytes.len() {
            match file.read(&mut bytes[read..])? {
                0 => break,
                length => read += length,
            }
        }
        for (offset, byte) in (self.at..).zip(self.turn) {
            let place = offset.checked_sub(*position).map(|place| place as usize);
            if let Some(place) = place.and_then(|place| bytes[..read].get_mut(place)) {
                *place = byte;
            }
        }
        *position += read as u64;
        Ok(read)
    }
}

impl ISequentialStream_Impl for Turned_Impl {
    fn Read(&self, to: *mut core::ffi::c_void, length: u32, read: *mut u32) -> HRESULT {
        if to.is_null() {
            return E_POINTER;
        }
        // SAFETY: the caller lends `length` bytes, zeroed first as they may hold anything.
        let bytes = unsafe {
            std::ptr::write_bytes(to.cast::<u8>(), 0, length as usize);
            std::slice::from_raw_parts_mut(to.cast::<u8>(), length as usize)
        };
        let Ok(filled) = Turned::read(self, bytes) else {
            return STG_E_READFAULT;
        };
        if !read.is_null() {
            unsafe { *read = filled as u32 };
        }
        match filled == bytes.len() {
            true => S_OK,
            false => S_FALSE,
        }
    }

    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Turned_Impl {
    fn Seek(&self, to: i64, origin: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let mut file = self.file.lock().unwrap_or_else(|lock| lock.into_inner());
        let from = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => file.1,
            STREAM_SEEK_END => self.size,
            _ => return Err(E_NOTIMPL.into()),
        };
        file.1 = from.checked_add_signed(to).ok_or(STG_E_READFAULT)?;
        if !now.is_null() {
            unsafe { *now = file.1 };
        }
        Ok(())
    }

    fn Stat(&self, about: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if about.is_null() {
            return Err(E_POINTER.into());
        }
        let known = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.size,
            ..Default::default()
        };
        unsafe { about.write(known) };
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
#[path = "windows_mirrored_video/tests/film.rs"]
mod tests;
