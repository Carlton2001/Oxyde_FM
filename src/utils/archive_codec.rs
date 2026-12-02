//! Stream compressions shared by compressed TAR and single compressed files.
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Codec {
    Gzip,
    Xz,
    Bzip2,
    Zstd,
    Lz4,
    Lzma,
}

/// Same order as the protocol quality: fast, normal, best.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Fast,
    Normal,
    Best,
}

// LZMA-alone streams can declare dictionaries up to 4 GiB; refuse them before allocation.
// In KiB, as lzma-rust2 counts it.
const LZMA_MEMORY_KB: u32 = 1024 * 1024;
/// 2^30 bytes, the same 1 GiB.
const ZSTD_WINDOW_LOG: u32 = 30;
// Bound multithreaded xz under the worker's 1 GiB job, with room for I/O buffers.
const XZ_ENCODER_MEMORY: u64 = 512 * 1024 * 1024;

fn invalid_stream() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid compressed stream")
}

impl Codec {
    /// Single compressed file suffix, without the TAR forms.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "gz" => Self::Gzip,
            "xz" => Self::Xz,
            "bz2" => Self::Bzip2,
            "zst" => Self::Zstd,
            "lz4" => Self::Lz4,
            "lzma" => Self::Lzma,
            _ => return None,
        })
    }

    fn magic_matches(self, header: &[u8]) -> bool {
        match self {
            Self::Gzip => header.starts_with(&[0x1f, 0x8b]),
            Self::Xz => header.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]),
            Self::Bzip2 => header.starts_with(b"BZh"),
            Self::Zstd => {
                header.len() >= 4 && {
                    let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
                    // A standard frame, or the skippable frame pzstd writes first.
                    magic == 0xFD2F_B528 || magic & 0xFFFF_FFF0 == 0x184D_2A50
                }
            }
            Self::Lz4 => {
                header.starts_with(&[0x04, 0x22, 0x4d, 0x18])
                    || header.starts_with(&[0x02, 0x21, 0x4c, 0x18])
            }
            // LZMA-alone has no magic; its first byte packs lc/lp/pb below 225.
            Self::Lzma => header.first().is_some_and(|props| *props < 225),
        }
    }

    /// Decoders accept concatenated members, as `gzip -d`, `xz -d` and `bzip2 -d` do.
    /// The prefix check refuses an empty or foreign file instead of decoding nothing.
    pub fn decoder<'a, R: Read + 'a>(self, mut source: R) -> io::Result<Box<dyn Read + 'a>> {
        let mut prefix = [0u8; 6];
        let mut length = 0;
        while length < prefix.len() {
            let count = source.read(&mut prefix[length..])?;
            if count == 0 {
                break;
            }
            length += count;
        }
        if !self.magic_matches(&prefix[..length]) {
            return Err(invalid_stream());
        }
        let source = io::Cursor::new(prefix[..length].to_vec()).chain(source);
        Ok(match self {
            Self::Gzip => Box::new(flate2::read::MultiGzDecoder::new(source)),
            // The same 1 GiB per block as LZMA-alone: past it, a clear memory limit
            // error rather than the worker's job limit cutting it short.
            Self::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(
                source,
                true,
                LZMA_MEMORY_KB,
            )),
            Self::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(source)),
            Self::Zstd => {
                let mut decoder = zstd::stream::read::Decoder::new(source)?;
                // Accepts `--long` windows up to 1 GiB, beyond zstd's 128 MiB default.
                decoder.window_log_max(ZSTD_WINDOW_LOG)?;
                Box::new(decoder)
            }
            Self::Lz4 => Box::new(Lz4Frames(lz4_flex::frame::FrameDecoder::new(Watched {
                inner: source,
                ended: false,
            }))),
            Self::Lzma => Box::new(lzma_rust2::LzmaReader::new_mem_limit(
                source,
                LZMA_MEMORY_KB,
                None,
            )?),
        })
    }

    /// LZMA-alone is legacy and stays read-only.
    pub fn writable(self) -> bool {
        self != Self::Lzma
    }

    pub fn encoder<W: Write>(
        self,
        output: W,
        level: Level,
        threads: usize,
    ) -> io::Result<Encoder<W>> {
        let pick = |fast: u32, normal: u32, best: u32| match level {
            Level::Fast => fast,
            Level::Normal => normal,
            Level::Best => best,
        };
        Ok(match self {
            Self::Gzip => Encoder::Gzip(flate2::write::GzEncoder::new(
                output,
                flate2::Compression::new(pick(1, 6, 9)),
            )),
            Self::Bzip2 => Encoder::Bzip2(bzip2::write::BzEncoder::new(
                output,
                bzip2::Compression::new(pick(1, 6, 9)),
            )),
            // Preset 8 has the 32 MiB dictionary of 7z best; preset 9 needs 674 MiB per thread.
            Self::Xz => xz_encoder(output, pick(1, 6, 8), threads)?,
            Self::Zstd => {
                let level = pick(1, 3, 19) as i32;
                let mut encoder = zstd::stream::write::Encoder::new(output, level)?;
                let count = threads.min(if level >= 19 { 2 } else { 8 });
                encoder.multithread(if count > 1 { count as u32 } else { 0 })?;
                encoder.window_log(23)?;
                Encoder::Zstd(encoder)
            }
            Self::Lz4 => Encoder::Lz4(lz4_flex::frame::FrameEncoder::with_frame_info(
                lz4_flex::frame::FrameInfo::new()
                    .block_size(lz4_flex::frame::BlockSize::Max4MB)
                    .content_checksum(true),
                output,
            )),
            Self::Lzma => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "LZMA output is not supported",
                ))
            }
        })
    }
}

/// `FrameDecoder` returns 0 at the end of each frame; `lz4 -d` continues with the next.
struct Lz4Frames<R: Read>(lz4_flex::frame::FrameDecoder<Watched<R>>);
struct Watched<R> {
    inner: R,
    ended: bool,
}
impl<R: Read> Read for Watched<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(bytes)?;
        self.ended |= count == 0 && !bytes.is_empty();
        Ok(count)
    }
}
impl<R: Read> Read for Lz4Frames<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        loop {
            // Each empty result consumed a frame end or a header: the source advances.
            let count = self.0.read(bytes)?;
            if count != 0 || bytes.is_empty() || self.0.get_ref().ended {
                return Ok(count);
            }
        }
    }
}

/// One thread streams a single block; several cut the input into independent blocks of
/// three dictionaries, as `xz -T` does, with as many threads as the memory bound allows.
fn xz_encoder<W: Write>(output: W, preset: u32, threads: usize) -> io::Result<Encoder<W>> {
    let mut options = lzma_rust2::XzOptions::with_preset(preset);
    let encoder = u64::from(options.lzma_options.get_memory_usage()) * 1024;
    let block = (3 * u64::from(options.lzma_options.dict_size)).max(1024 * 1024);
    // Each thread holds its encoder, its input block and up to as much output for
    // incompressible data; one more block waits in the queue, one fills and one waits
    // to be written in order.
    let usage = |count: u64| count * (encoder + 2 * block) + 3 * block;
    let mut count = threads.max(1) as u64;
    while count > 1 && usage(count) > XZ_ENCODER_MEMORY {
        count -= 1;
    }
    if count == 1 {
        return Ok(Encoder::Xz(lzma_rust2::XzWriter::new(output, options)?));
    }
    options.set_block_size(std::num::NonZeroU64::new(block));
    Ok(Encoder::XzMt(lzma_rust2::XzWriterMt::new(
        output,
        options,
        count as u32,
    )?))
}

pub enum Encoder<W: Write> {
    Gzip(flate2::write::GzEncoder<W>),
    Xz(lzma_rust2::XzWriter<W>),
    XzMt(lzma_rust2::XzWriterMt<W>),
    Bzip2(bzip2::write::BzEncoder<W>),
    Zstd(zstd::stream::write::Encoder<'static, W>),
    Lz4(lz4_flex::frame::FrameEncoder<W>),
}

impl<W: Write> Encoder<W> {
    pub fn finish(self) -> io::Result<W> {
        match self {
            Self::Gzip(encoder) => encoder.finish(),
            Self::Xz(encoder) => encoder.finish(),
            Self::XzMt(encoder) => encoder.finish(),
            Self::Bzip2(encoder) => encoder.finish(),
            Self::Zstd(encoder) => encoder.finish(),
            Self::Lz4(encoder) => encoder.finish().map_err(io::Error::other),
        }
    }
}

impl<W: Write> Write for Encoder<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Gzip(encoder) => encoder.write(bytes),
            Self::Xz(encoder) => encoder.write(bytes),
            Self::XzMt(encoder) => encoder.write(bytes),
            Self::Bzip2(encoder) => encoder.write(bytes),
            Self::Zstd(encoder) => encoder.write(bytes),
            Self::Lz4(encoder) => encoder.write(bytes),
        }
    }
    // A codec flush ends a block (and the xz multithreaded encoder refuses
    // sync flushes); only `finish` terminates the stream.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "archive_codec/tests/codec.rs"]
mod tests;
