//! Writes gathered across the seeks of a ZIP: its writer asks where it is several times for
//! each member, and goes back to complete its header. `io::BufWriter` sends what it holds each
//! time, so small members would share no block.
use super::MAX_BLOCK;
use std::io::{self, Seek, SeekFrom, Write};

/// The output of a new archive. What is not flushed is lost: only a finished archive is.
pub(super) struct Gathered<W> {
    output: W,
    /// The bytes that go from `start` on, and the place in them.
    buffer: Vec<u8>,
    start: u64,
    cursor: usize,
    /// Of what the output holds.
    end: u64,
}
impl<W: Write + Seek> Gathered<W> {
    /// `output` is empty.
    pub(super) fn new(output: W) -> Self {
        Self {
            output,
            buffer: Vec::with_capacity(MAX_BLOCK),
            start: 0,
            cursor: 0,
            end: 0,
        }
    }
    fn position(&self) -> u64 {
        self.start + self.cursor as u64
    }
    fn buffered_end(&self) -> u64 {
        self.start + self.buffer.len() as u64
    }
    /// Of the whole archive. Going past it is not enough to extend it.
    fn total(&self) -> u64 {
        if self.buffer.is_empty() {
            return self.end;
        }
        self.end.max(self.buffered_end())
    }
    fn send(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            // Everything again, should a first try have failed on the way.
            self.output.seek(SeekFrom::Start(self.start))?;
            self.output.write_all(&self.buffer)?;
            self.end = self.total();
        }
        self.start = self.position();
        self.cursor = 0;
        self.buffer.clear();
        Ok(())
    }
}
impl<W: Write + Seek> Write for Gathered<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.cursor == MAX_BLOCK {
            self.send()?;
        }
        if self.buffer.is_empty() && bytes.len() >= MAX_BLOCK {
            self.output.seek(SeekFrom::Start(self.start))?;
            let count = self.output.write(bytes)?;
            self.start += count as u64;
            self.end = self.end.max(self.start);
            return Ok(count);
        }
        let over = self.buffer.len() - self.cursor;
        let count = if over == 0 {
            let count = bytes.len().min(MAX_BLOCK - self.cursor);
            self.buffer.extend_from_slice(&bytes[..count]);
            count
        } else {
            let count = bytes.len().min(over);
            self.buffer[self.cursor..self.cursor + count].copy_from_slice(&bytes[..count]);
            count
        };
        self.cursor += count;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.send()?;
        self.output.flush()
    }
}
impl<W: Write + Seek> Seek for Gathered<W> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::Current(delta) => self.position().checked_add_signed(delta),
            SeekFrom::End(delta) => self.total().checked_add_signed(delta),
        };
        let place = place.ok_or(io::ErrorKind::InvalidInput)?;
        if (self.start..=self.buffered_end()).contains(&place) {
            self.cursor = (place - self.start) as usize;
        } else {
            self.send()?;
            self.start = place;
        }
        Ok(place)
    }
}

#[cfg(test)]
#[path = "tests/gathered.rs"]
mod tests;
