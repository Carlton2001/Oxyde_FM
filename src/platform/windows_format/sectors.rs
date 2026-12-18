//! Unbuffered reads and writes of a volume, through an aligned staging buffer.
use super::device::Device;
use crate::commands::volume_format::capacity::Medium;
use crate::commands::volume_format::fat32::Sectors;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::OVERLAPPED;

/// Unbuffered transfers need buffers aligned on the sector; 4 KiB covers every size.
const ALIGN: usize = 4096;
const STAGE: usize = 4 * 1024 * 1024;

/// Keeps the system's last error, which the I/O error loses, for the window to explain.
pub(super) struct Unbuffered<'a> {
    volume: &'a Device,
    sector: usize,
    buffer: Vec<u8>,
    start: usize,
    pub(super) error: Option<windows::core::Error>,
}

impl<'a> Unbuffered<'a> {
    pub(super) fn new(volume: &'a Device, sector: usize) -> Self {
        let buffer = vec![0u8; STAGE + ALIGN];
        let start = buffer.as_ptr().align_offset(ALIGN);
        Self {
            volume,
            sector,
            buffer,
            start,
            error: None,
        }
    }

    fn check(&self, offset: u64, length: usize) -> std::io::Result<()> {
        if !offset.is_multiple_of(self.sector as u64) || !length.is_multiple_of(self.sector) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    /// Moves `length` bytes at `offset` between the staging buffer and the volume.
    fn transfer(&mut self, offset: u64, length: usize, write: bool) -> std::io::Result<()> {
        let mut overlapped = OVERLAPPED::default();
        overlapped.Anonymous.Anonymous.Offset = offset as u32;
        overlapped.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
        let mut moved = 0u32;
        let staged = &mut self.buffer[self.start..self.start + length];
        // SAFETY: a synchronous handle; the buffer and the position outlive the call.
        let result = unsafe {
            if write {
                WriteFile(
                    self.volume.handle(),
                    Some(staged),
                    Some(&mut moved),
                    Some(&mut overlapped),
                )
            } else {
                ReadFile(
                    self.volume.handle(),
                    Some(staged),
                    Some(&mut moved),
                    Some(&mut overlapped),
                )
            }
        };
        if let Err(error) = result {
            let io = std::io::Error::from(error.clone());
            self.error = Some(error);
            return Err(io);
        }
        if moved as usize != length {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}

impl Sectors for Unbuffered<'_> {
    fn write_at(&mut self, mut offset: u64, data: &[u8]) -> std::io::Result<()> {
        self.check(offset, data.len())?;
        for piece in data.chunks(STAGE) {
            self.buffer[self.start..self.start + piece.len()].copy_from_slice(piece);
            self.transfer(offset, piece.len(), true)?;
            offset += piece.len() as u64;
        }
        Ok(())
    }
}

impl Medium for Unbuffered<'_> {
    fn read_at(&mut self, mut offset: u64, data: &mut [u8]) -> std::io::Result<()> {
        self.check(offset, data.len())?;
        for piece in data.chunks_mut(STAGE) {
            self.transfer(offset, piece.len(), false)?;
            piece.copy_from_slice(&self.buffer[self.start..self.start + piece.len()]);
            offset += piece.len() as u64;
        }
        Ok(())
    }
}
