//! Muted hover videos through GStreamer, as Totem and the video thumbnailer Nautilus
//! runs decode them. Decoding stays in a self-worker; `stream` is the parent side.
use super::linux_gstreamer::{Player, PAUSED, PLAYING, READY};
use crate::models::CommandError;
use image::RgbaImage;
use std::ffi::CStr;
use std::path::Path;
use std::time::Duration;

mod stream;

pub(super) use stream::stream;

/// Longest side of hover frames, as on Windows.
const SIDE: u32 = 640;
/// Video only, scaled by playbin's own converter, then BGRA for the UI. The sink
/// does not wait for the clock: the UI paces frames by their timestamps. playbin3
/// selects the video stream alone, where playbin still queued the ignored audio:
/// 205 MiB instead of 770 MiB for a 4K HEVC clip. It leaves turning the pictures of a phone
/// held upright to its sink: once scaled, there are fewer pixels to turn.
const PLAYER: &CStr = c"playbin3 flags=video";
const OUTPUT: &CStr = c"videoconvert ! videoscale ! videoflip video-direction=auto ! \
    video/x-raw,format=BGRA,pixel-aspect-ratio=1/1,width=[1,640],height=[1,640] ! \
    appsink name=frames sync=false max-buffers=2";
/// Pause between loops, as on Windows.
const LOOP_PAUSE: Duration = Duration::from_millis(200);
const PULL_TIMEOUT: Duration = Duration::from_millis(100);

/// Grid thumbnails: scaled by playbin's converter straight to the grid's size.
const GRID_SIDE: u32 = 128;
const GRID_OUTPUT: &CStr = c"videoconvert ! videoscale ! videoflip video-direction=auto ! \
    video/x-raw,format=BGRA,pixel-aspect-ratio=1/1,width=[1,128],height=[1,128] ! \
    appsink name=frames sync=false max-buffers=1";
/// The same for the gallery.
const GALLERY_SIDE: u32 = 512;
const GALLERY_OUTPUT: &CStr = c"videoconvert ! videoscale ! videoflip video-direction=auto ! \
    video/x-raw,format=BGRA,pixel-aspect-ratio=1/1,width=[1,512],height=[1,512] ! \
    appsink name=frames sync=false max-buffers=1";
const GRID_DEADLINE: Duration = Duration::from_secs(10);

/// Worker side: the paused key frame at or before `video_thumbnail::AT`, or the first
/// frame of a shorter video. Seeking rather than playing the first two seconds.
pub(super) fn grid_frame(path: &Path, gallery: bool) -> Result<RgbaImage, CommandError> {
    let (side, output) = if gallery {
        (GALLERY_SIDE, GALLERY_OUTPUT)
    } else {
        (GRID_SIDE, GRID_OUTPUT)
    };
    let player = Player::open(path, PLAYER, output, PAUSED)?;
    let deadline = std::time::Instant::now() + GRID_DEADLINE;
    let first = preroll(&player, side, deadline)?;
    let at = super::video_thumbnail::AT;
    if player.duration().is_some_and(|duration| duration > at) && player.seek_key_before(at) {
        // A failed seek still leaves the first frame.
        if let Ok(frame) = preroll(&player, side, deadline) {
            return Ok(frame);
        }
    }
    Ok(first)
}

fn preroll(
    player: &Player,
    side: u32,
    deadline: std::time::Instant,
) -> Result<RgbaImage, CommandError> {
    loop {
        let events = player.events();
        if let Some(error) = events.error {
            return Err(CommandError::Other(error));
        }
        if events.video == Some(false) {
            return Err(CommandError::Other("No video stream".into()));
        }
        if let Some(sample) = player.pull(PULL_TIMEOUT, true) {
            return Ok(sample.image(side)?.0);
        }
        if std::time::Instant::now() >= deadline {
            return Err(CommandError::Other(
                "Video thumbnail exceeded its deadline".into(),
            ));
        }
    }
}

/// Worker side: frames in a loop until `on_frame` declines one.
pub(super) fn decode(
    path: &Path,
    on_frame: &mut dyn FnMut(RgbaImage, Duration) -> bool,
) -> Result<(), CommandError> {
    let player = Player::open(path, PLAYER, OUTPUT, PLAYING)?;
    let mut pts = Duration::ZERO;
    let mut looped_frame = false;
    // The bus says when the stream ended: the sink also reports an end before playbin3
    // has added it, once it knows the streams. Frames still queued come first.
    let mut ended = false;
    loop {
        let events = player.events();
        if let Some(error) = events.error {
            return Err(CommandError::Other(error));
        }
        if events.video == Some(false) {
            return Err(CommandError::Other("No video stream".into()));
        }
        ended |= events.ended;
        if let Some(sample) = player.pull(if ended { Duration::ZERO } else { PULL_TIMEOUT }, false)
        {
            let (image, at) = sample.image(SIDE)?;
            pts = at.unwrap_or(pts);
            looped_frame = true;
            if !on_frame(image, pts) {
                return Ok(());
            }
        } else if ended {
            if !looped_frame {
                return Err(CommandError::Other(
                    "Video stream ended without a frame".into(),
                ));
            }
            std::thread::sleep(LOOP_PAUSE);
            // Like the Windows reader opened again; READY keeps the file.
            if !(player.set_state(READY) && player.set_state(PLAYING)) {
                return Err(CommandError::Other("Cannot loop the video".into()));
            }
            looped_frame = false;
            ended = false;
        } else {
            // A sink that playbin3 has not started yet answers at once.
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
#[path = "linux_video/tests/video.rs"]
mod tests;
