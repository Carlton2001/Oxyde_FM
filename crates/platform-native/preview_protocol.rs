//! Bridge between the raw preview protocol and the application's image buffers.
//! Keep image's unified decoder features out of the protocol.
use image::{Delay, Frame, RgbaImage};
use oxyde_preview_protocol::wire;
use std::io::{self, Write};
pub use wire::{
    reply_kind_with, Limits, ReplyKind, MAX_PIXELS, MAX_REPLY, MAX_TEXT, PREVIEW, VIEWER,
    VIEWER_MAX_REPLY,
};

/// The protocol's reply with this buffer: one type for every host of the bridge, which
/// lets the interface name what the native service returns. All wire checks live in the
/// protocol.
pub type Reply = wire::Reply<Frame>;

pub fn encode(reply: Reply, out: &mut impl Write) -> io::Result<()> {
    wire::encode_with(reply, out, |frame| {
        let delay = frame.delay().numer_denom_ms();
        let image = frame.into_buffer();
        wire::Frame {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
            delay,
        }
    })
}

fn image(frame: wire::Frame) -> io::Result<Frame> {
    let image = RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        .ok_or_else(|| io::Error::other("Invalid preview worker reply"))?;
    let (num, den) = frame.delay;
    Ok(Frame::from_parts(
        image,
        0,
        0,
        Delay::from_numer_denom_ms(num, den),
    ))
}

pub fn decode(bytes: &[u8]) -> io::Result<Reply> {
    decode_with(bytes, PREVIEW)
}

pub fn decode_with(bytes: &[u8], limits: Limits) -> io::Result<Reply> {
    wire::decode_as(bytes, limits, image)
}

pub fn decode_owned_with(bytes: Vec<u8>, limits: Limits) -> io::Result<Reply> {
    wire::decode_owned_as(bytes, limits, image)
}

#[cfg(test)]
#[path = "preview_protocol/tests/delays.rs"]
mod delay_tests;

#[cfg(test)]
#[path = "preview_protocol/tests/owned.rs"]
mod owned_tests;

#[cfg(test)]
#[path = "preview_protocol/tests/frames.rs"]
mod tests;
