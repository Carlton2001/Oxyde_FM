//! The bridge to `image` buffers, `preview_protocol.rs`. The interface and the image
//! worker compile it too: tested here, it is tested once per system.
use crate::preview_protocol::*;
use image::{Delay, Frame, RgbaImage};

#[path = "delays.rs"]
mod delay_tests;
#[path = "owned.rs"]
mod owned_tests;
#[path = "frames.rs"]
mod tests;
