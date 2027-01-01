//! Compressed members one after the other, each with the checksum of its own content, which is
//! only compared once the member is read to its end.
use super::{invalid_stream, LZMA_MEMORY_KB, READ_BUFFER, ZSTD_WINDOW_LOG};
use std::io::{self, BufRead, BufReader, Read};
use zstd::stream::{
    raw::{self, InBuffer, Operation, OutBuffer, WriteBuf},
    zio,
};

/// Decoded content, whose reader may be done before the compressed data is: a TAR says where
/// it ends.
pub trait Stream: Read {
    /// From now on the current member is the last one: what follows it, padding, foreign
    /// bytes or other members, is neither read nor refused.
    fn end_with_member(&mut self);
}

/// Nothing to compare at its end.
pub struct Plain<R> {
    reader: R,
    ended: bool,
}
impl<R> Plain<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            ended: false,
        }
    }
}
impl<R: Read> Read for Plain<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.ended {
            return Ok(0);
        }
        self.reader.read(bytes)
    }
}
impl<R: Read> Stream for Plain<R> {
    fn end_with_member(&mut self) {
        self.ended = true;
    }
}

/// A decoder of one member, which returns 0 once its checksum is right.
pub(super) trait Member: Read {
    type Source: BufRead;
    /// Zeros may follow a member, by four.
    const PADDED: bool = false;
    fn start(source: Self::Source) -> Self;
    fn source(&mut self) -> &mut Self::Source;
    fn into_source(self) -> Self::Source;
}
impl<R: BufRead> Member for flate2::bufread::GzDecoder<R> {
    type Source = R;
    fn start(source: R) -> Self {
        Self::new(source)
    }
    fn source(&mut self) -> &mut R {
        self.get_mut()
    }
    fn into_source(self) -> R {
        self.into_inner()
    }
}
impl<R: BufRead> Member for bzip2::bufread::BzDecoder<R> {
    type Source = R;
    fn start(source: R) -> Self {
        Self::new(source)
    }
    fn source(&mut self) -> &mut R {
        self.get_mut()
    }
    fn into_source(self) -> R {
        self.into_inner()
    }
}
impl<R: BufRead> Member for lzma_rust2::XzReader<R> {
    type Source = R;
    const PADDED: bool = true;
    fn start(source: R) -> Self {
        // The same 1 GiB per block as LZMA-alone: past it, a clear memory limit
        // error rather than the worker's job limit cutting it short.
        Self::new_mem_limit(source, false, LZMA_MEMORY_KB)
    }
    fn source(&mut self) -> &mut R {
        self.inner_mut()
    }
    fn into_source(self) -> R {
        self.into_inner()
    }
}

pub(super) struct Members<M> {
    /// Kept until the next one starts: a read interrupted in between is done again.
    member: Option<M>,
    padding: u64,
    last: bool,
}
impl<M: Member> Members<M> {
    pub(super) fn new(source: M::Source) -> Self {
        Self {
            member: Some(M::start(source)),
            padding: 0,
            last: false,
        }
    }
}
impl<M: Member> Read for Members<M> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        while let Some(member) = &mut self.member {
            let count = member.read(bytes)?;
            if count != 0 || bytes.is_empty() || self.last {
                return Ok(count);
            }
            let source = member.source();
            loop {
                let next = source.fill_buf()?;
                let zeros = next.iter().take_while(|byte| **byte == 0).count();
                if !M::PADDED || zeros == 0 {
                    break;
                }
                source.consume(zeros);
                self.padding += zeros as u64;
            }
            if source.fill_buf()?.is_empty() {
                // A source that ends ends for good: the same is found again.
                return if self.padding.is_multiple_of(4) {
                    Ok(0)
                } else {
                    Err(invalid_stream())
                };
            }
            if !std::mem::take(&mut self.padding).is_multiple_of(4) {
                return Err(invalid_stream());
            }
            self.member = self.member.take().map(|it| M::start(it.into_source()));
        }
        Ok(0)
    }
}
impl<M: Member> Stream for Members<M> {
    fn end_with_member(&mut self) {
        self.last = true;
    }
}

/// `FrameDecoder` returns 0 at the end of each frame; `lz4 -d` continues with the next.
pub(super) struct Lz4Frames<R: Read> {
    decoder: lz4_flex::frame::FrameDecoder<Watched<R>>,
    /// Some of the current frame was given, and not its end.
    inside: bool,
    last: bool,
}
struct Watched<R> {
    inner: R,
    /// What the current frame begins with.
    magic: Vec<u8>,
    ended: bool,
}
impl<R> Watched<R> {
    /// Frames of the first format end with the source, without a mark.
    fn unmarked(&self) -> bool {
        self.magic == [0x02, 0x21, 0x4c, 0x18]
    }
}
impl<R: Read> Read for Watched<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(bytes)?;
        self.ended |= count == 0 && !bytes.is_empty();
        let missing = 4usize.saturating_sub(self.magic.len());
        self.magic.extend_from_slice(&bytes[..count.min(missing)]);
        Ok(count)
    }
}
impl<R: Read> Lz4Frames<R> {
    pub(super) fn new(inner: R) -> Self {
        Self {
            decoder: lz4_flex::frame::FrameDecoder::new(Watched {
                inner,
                magic: Vec::new(),
                ended: false,
            }),
            inside: false,
            last: false,
        }
    }
}
impl<R: Read> Read for Lz4Frames<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        loop {
            // Each empty result consumed a frame end or a header: the source advances.
            let count = self.decoder.read(bytes)?;
            if count != 0 || bytes.is_empty() {
                self.inside |= count != 0;
                return Ok(count);
            }
            let source = self.decoder.get_mut();
            if source.ended {
                // The decoder takes a frame cut between two blocks for a whole one.
                if self.last && self.inside && !source.unmarked() {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                return Ok(0);
            }
            source.magic.clear();
            self.inside = false;
            if self.last {
                return Ok(0);
            }
        }
    }
}
impl<R: Read> Stream for Lz4Frames<R> {
    fn end_with_member(&mut self) {
        self.last = true;
    }
}

/// The frames share one decoder and its window.
pub(super) struct ZstdFrames<R> {
    reader: zio::Reader<BufReader<R>, Frames>,
    last: bool,
}
impl<R: Read> ZstdFrames<R> {
    pub(super) fn new(source: R) -> io::Result<Self> {
        let mut decoder = raw::Decoder::new()?;
        // Accepts `--long` windows up to 1 GiB, beyond zstd's 128 MiB default.
        decoder.set_parameter(raw::DParameter::WindowLogMax(ZSTD_WINDOW_LOG))?;
        Ok(Self {
            reader: zio::Reader::new(
                BufReader::with_capacity(READ_BUFFER.max(zstd::zstd_safe::DCtx::in_size()), source),
                Frames {
                    decoder,
                    ended: false,
                },
            ),
            last: false,
        })
    }
}
impl<R: Read> Read for ZstdFrames<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        // The end of the frame may have come with its last bytes.
        if self.last && self.reader.operation_mut().ended {
            return Ok(0);
        }
        self.reader.read(bytes)
    }
}
impl<R: Read> Stream for ZstdFrames<R> {
    fn end_with_member(&mut self) {
        self.last = true;
        self.reader.set_single_frame();
    }
}
struct Frames {
    decoder: raw::Decoder<'static>,
    /// Between two frames.
    ended: bool,
}
impl Operation for Frames {
    fn run<C: WriteBuf + ?Sized>(
        &mut self,
        input: &mut InBuffer<'_>,
        output: &mut OutBuffer<'_, C>,
    ) -> io::Result<usize> {
        let hint = self.decoder.run(input, output)?;
        self.ended |= hint == 0;
        Ok(hint)
    }
    fn flush<C: WriteBuf + ?Sized>(&mut self, output: &mut OutBuffer<'_, C>) -> io::Result<usize> {
        self.decoder.flush(output)
    }
    fn reinit(&mut self) -> io::Result<()> {
        self.ended = false;
        self.decoder.reinit()
    }
    fn finish<C: WriteBuf + ?Sized>(
        &mut self,
        output: &mut OutBuffer<'_, C>,
        finished_frame: bool,
    ) -> io::Result<usize> {
        self.decoder.finish(output, finished_frame)
    }
}
