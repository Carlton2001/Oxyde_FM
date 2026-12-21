//! Bridge between the raw preview protocol and the application's image buffers.
//! Keep image's unified decoder features out of the protocol.
use image::{Delay, Frame, RgbaImage};
use oxyde_preview_protocol::wire;
use std::io::{self, Write};
pub use wire::{
    reply_kind_with, Limits, ReplyKind, MAX_PIXELS, MAX_REPLY, MAX_TEXT, PREVIEW, VIEWER,
    VIEWER_MAX_REPLY,
};

/// Retain the original enum, including imports of individual variants.
/// Conversion only moves the frame vector. All wire checks live in the protocol.
pub enum Reply {
    Images {
        frames: Vec<Frame>,
        limited: bool,
        natural_size: Option<(u32, u32)>,
    },
    Text(String),
    Error {
        limit: bool,
        detail: String,
    },
}

impl From<wire::Reply<Frame>> for Reply {
    fn from(reply: wire::Reply<Frame>) -> Self {
        match reply {
            wire::Reply::Images {
                frames,
                limited,
                natural_size,
            } => Self::Images {
                frames,
                limited,
                natural_size,
            },
            wire::Reply::Text(text) => Self::Text(text),
            wire::Reply::Error { limit, detail } => Self::Error { limit, detail },
        }
    }
}

pub fn encode(reply: Reply, out: &mut impl Write) -> io::Result<()> {
    let reply = match reply {
        Reply::Images {
            frames,
            limited,
            natural_size,
        } => wire::Reply::Images {
            frames,
            limited,
            natural_size,
        },
        Reply::Text(text) => wire::Reply::Text(text),
        Reply::Error { limit, detail } => wire::Reply::Error { limit, detail },
    };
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
    wire::decode_as(bytes, limits, image).map(Reply::from)
}

pub fn decode_owned_with(bytes: Vec<u8>, limits: Limits) -> io::Result<Reply> {
    wire::decode_owned_as(bytes, limits, image).map(Reply::from)
}
