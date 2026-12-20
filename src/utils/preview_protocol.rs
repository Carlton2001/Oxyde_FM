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

#[cfg(test)]
#[path = "preview_protocol/tests/delays.rs"]
mod delay_tests;

#[cfg(test)]
#[path = "preview_protocol/tests/owned.rs"]
mod owned_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixels_and_delays_roundtrip_without_image_decoder() {
        let frame = Frame::from_parts(
            RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 4])),
            0,
            0,
            Delay::from_numer_denom_ms(30, 1),
        );
        let mut bytes = Vec::new();
        encode(
            Reply::Images {
                frames: vec![frame],
                limited: true,
                natural_size: Some((21, 30)),
            },
            &mut bytes,
        )
        .unwrap();
        let Reply::Images {
            frames,
            limited,
            natural_size,
        } = decode(&bytes).unwrap()
        else {
            panic!()
        };
        assert!(limited);
        assert_eq!(natural_size, Some((21, 30)));
        assert_eq!(frames[0].buffer().as_raw(), &[1, 2, 3, 4, 1, 2, 3, 4]);
        assert_eq!(frames[0].delay().numer_denom_ms(), (30, 1));
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err());
        }
        bytes.push(0);
        assert!(decode(&bytes).is_err());
    }
    #[test]
    fn malformed_sizes_counts_delays_and_flags_are_refused() {
        for (flag, count, width, height, num, den) in [
            (4, 1, 1, 1, 0, 1),
            (0, 0, 1, 1, 0, 1),
            (0, 257, 1, 1, 0, 1),
            (0, 1, 0, 1, 0, 1),
            (0, 1, 1025, 1, 0, 1),
            (0, 1, 1, 1, 0, 0),
        ] {
            let mut bytes = b"OXYP1".to_vec();
            bytes.extend([0, flag]);
            for value in [count, width, height, num, den] {
                bytes.extend(u32::to_le_bytes(value));
            }
            bytes.extend([0; 4]);
            assert!(decode(&bytes).is_err());
        }
    }
    #[test]
    fn text_and_errors_are_bounded_and_typed() {
        use super::Reply::{Error, Text};
        for reply in [
            Text("école".into()),
            Error {
                limit: true,
                detail: "limit".into(),
            },
        ] {
            let mut bytes = Vec::new();
            encode(reply, &mut bytes).unwrap();
            assert!(decode(&bytes).is_ok());
        }
        assert!(encode(Reply::Text("a".repeat(MAX_TEXT + 1)), &mut Vec::new()).is_err());
        assert!(decode(&vec![0; MAX_REPLY + 1]).is_err());
    }
}
