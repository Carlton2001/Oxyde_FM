//! Worker side: plays the file, applies commands, reports and sends frames.
use super::super::linux_gstreamer::{Player, PAUSED, PLAYING};
use super::super::viewer_media::{
    encode_media_info, encode_media_report, MediaInfo, MAX_VOLUME, MEDIA_ENDED, MEDIA_FAILED,
    MEDIA_LOADING, MEDIA_PAUSED, MEDIA_PLAYING,
};
use super::{Command, FRAME, MAX_SIDE, REPORT};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

/// Sound and picture, without subtitles; the sound goes to the desktop's default output.
/// Native video leaves the picture unscaled up to the output, which then knows the
/// source size and converts and scales in one pass. The volume is set before the first
/// sample, so a lowered level never starts loud.
fn player(volume: u8) -> CString {
    CString::new(format!(
        "playbin3 flags=video+audio+soft-volume+deinterlace+native-video volume={}",
        gain(volume)
    ))
    .expect("no NUL in the player")
}

/// Linear, as playbin3 and Windows' media engine take it: 100 % is the file's level.
fn gain(volume: u8) -> f64 {
    f64::from(volume.min(MAX_VOLUME)) / f64::from(MAX_VOLUME)
}
const PULL_TIMEOUT: Duration = Duration::from_millis(20);
const REPORT_INTERVAL: Duration = Duration::from_millis(100);
/// Resizing renegotiates the scaler: wait until the Viewer's size settles.
const RESIZE_SETTLE: Duration = Duration::from_millis(150);
/// A stream still buffering can refuse a seek for a moment. Past this, the seek is given
/// up and the reports follow the position the player kept.
const SEEK_RETRY: Duration = Duration::from_secs(2);
/// A seek under way is left to show its frame before the next one, so that a held key or
/// a drag keeps the picture moving. Past this, the next one interrupts it.
const SEEK_SETTLE: Duration = Duration::from_secs(2);

/// Frames scaled to the displayed size, without enlarging; the sink follows the clock,
/// dropping a frame rather than delaying the sound when Oxyde falls behind. A video filmed
/// upright is turned as its file says, between two scalers: the first leaves fewer pixels to
/// turn, the second fits what was turned. The player learns the turn after the size, and
/// stops when nothing after it can take the turned one.
///
/// A size changes while the next picture, scaled to the old one, is on its way: `delayed`
/// lets that one through, where the player would stop on it.
fn video_output(width: u32, height: u32) -> CString {
    let [filmed, shown] = caps(width, height);
    CString::new(format!(
        "videoconvertscale name=source ! \
        capsfilter name=filmed caps-change-mode=delayed caps=\"{}\" ! \
        videoflip video-direction=auto ! \
        videoconvertscale ! capsfilter name=size caps-change-mode=delayed caps=\"{}\" ! \
        appsink name=frames max-buffers=1 drop=true",
        filmed.to_string_lossy(),
        shown.to_string_lossy()
    ))
    .expect("no NUL in caps")
}

/// The longest side a frame may have, for a side of the Viewer.
fn bound(side: u32) -> u32 {
    if side == 0 {
        MAX_SIDE
    } else {
        side.clamp(16, MAX_SIDE)
    }
}

/// The sizes a frame may have as filmed, where it fits whichever way it is turned, then
/// as shown.
fn caps(width: u32, height: u32) -> [CString; 2] {
    let (width, height) = (bound(width), bound(height));
    let side = width.max(height);
    [("", side, side), (",format=BGRA", width, height)].map(|(format, width, height)| {
        CString::new(format!(
            "video/x-raw{format},pixel-aspect-ratio=1/1,width=[1,{width}],height=[1,{height}]"
        ))
        .expect("no NUL in caps")
    })
}

/// The size of the source, turned or not as the `frame` made from it.
pub(super) fn as_shown((width, height): (u32, u32), frame: (u32, u32)) -> [u32; 2] {
    let ratio = |(width, height): (u32, u32)| (f64::from(width) / f64::from(height)).ln();
    let (source, frame) = (ratio((width, height)), ratio(frame));
    if (frame - source).abs() > (frame + source).abs() {
        [height, width]
    } else {
        [width, height]
    }
}

/// Whether the picture `shown`, of a source of that `size`, is smaller than the one a Viewer
/// of `bounds` would receive.
pub(super) fn outgrown(size: [u32; 2], shown: [u32; 2], bounds: [u32; 2]) -> bool {
    let fit = |side: usize| f64::from(bounds[side]) / f64::from(size[side].max(1));
    let scale = fit(0).min(fit(1)).min(1.0);
    // A rounded side can be a pixel short.
    (0..2).any(|side| f64::from(size[side]) * scale > f64::from(shown[side]) + 1.0)
}

fn packet(kind: u8, parts: &[&[u8]], output: &mut impl Write) -> io::Result<()> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    output.write_all(&(length as u32).to_le_bytes())?;
    output.write_all(&[kind])?;
    for part in parts {
        output.write_all(part)?;
    }
    output.flush()
}

pub(in crate::platform) fn run(path: &Path) -> io::Result<()> {
    let (sender, commands) = mpsc::channel();
    // Commands arrive on their own thread; Oxyde closing the pipe ends the player.
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut bytes = [0; Command::BYTES];
        while input.read_exact(&mut bytes).is_ok() && sender.send(Command::decode(&bytes)).is_ok() {
        }
    });
    let Ok(mut command) = commands.recv() else {
        return Ok(());
    };
    let mut output = io::stdout().lock();
    let report = |status: u8,
                  position: u64,
                  duration: u64,
                  size: [u32; 2],
                  seek_id: u32,
                  output: &mut io::StdoutLock| {
        packet(
            REPORT,
            &[
                &encode_media_report(status, position, duration, size),
                &seek_id.to_le_bytes(),
            ],
            output,
        )
    };
    let player = match Player::open(
        path,
        &player(command.volume),
        &video_output(command.width, command.height),
        if command.paused { PAUSED } else { PLAYING },
    ) {
        Ok(player) => player,
        Err(error) => {
            log::warn!("Viewer media worker: {error}");
            return report(MEDIA_FAILED, 0, 0, [0; 2], 0, &mut output);
        }
    };
    let mut loaded = false;
    let mut ended = false;
    let mut applied_seek: u32 = 0;
    let mut size = [0; 2];
    let mut shown = (0, 0);
    let mut shown_size = [0; 2];
    let mut last_report = Instant::now()
        .checked_sub(REPORT_INTERVAL)
        .unwrap_or_else(Instant::now);
    let mut resized: Option<Instant> = None;
    // The size changed, and a paused sink keeps the picture made for the last one.
    let mut remake = false;
    // The command that ended the wait of a player at rest.
    let mut awaited: Option<Command> = None;
    let mut position = Duration::from_millis(command.seek_ms);
    // The seek the player refused, and since when.
    let mut refused: Option<(u32, Instant)> = None;
    // When the seek under way started.
    let mut seeking: Option<Instant> = None;
    // Decoders found missing may follow the stream description: it is sent again.
    let mut info = None;
    let mut missing = MediaInfo::default();
    loop {
        loop {
            match awaited.take().map_or_else(|| commands.try_recv(), Ok) {
                Ok(next) => {
                    if (next.width, next.height) != (command.width, command.height) {
                        resized = Some(Instant::now());
                    }
                    if next.paused != command.paused && !ended {
                        player.set_state(if next.paused { PAUSED } else { PLAYING });
                    }
                    if next.volume != command.volume {
                        player.set_volume(gain(next.volume));
                    }
                    command = next;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        let events = player.events();
        let newly_missing = events.missing.missing_decoders & !missing.missing_decoders != 0;
        missing.missing_decoders |= events.missing.missing_decoders;
        missing.video_codec = missing.video_codec.max(events.missing.video_codec);
        missing.audio_codec = missing.audio_codec.max(events.missing.audio_codec);
        if events.error.is_some() && info.is_none() && missing.missing_decoders != 0 {
            info = Some(MediaInfo::default());
        }
        if let Some(described) = events.info {
            info = Some(described);
        }
        if let Some(info) = info
            .as_mut()
            .filter(|_| events.info.is_some() || newly_missing || events.error.is_some())
        {
            // Streams without a decoder are left out of the selection: their codecs come from here.
            info.missing_decoders = missing.missing_decoders;
            if info.video_codec == 0 {
                info.video_codec = missing.video_codec;
            }
            if info.audio_codec == 0 {
                info.audio_codec = missing.audio_codec;
            }
            packet(
                REPORT,
                &[&encode_media_info(info), &applied_seek.to_le_bytes()],
                &mut output,
            )?;
        }
        if let Some(error) = events.error {
            log::warn!("Viewer media worker: {error}");
            return report(
                MEDIA_FAILED,
                position.as_millis() as u64,
                0,
                size,
                applied_seek,
                &mut output,
            );
        }
        loaded |= events.settled;
        ended |= events.ended;
        if events.settled
            || events.ended
            || seeking.is_some_and(|since| since.elapsed() >= SEEK_SETTLE)
        {
            seeking = None;
        }
        // A seek waits for the media to load; a new one also leaves the end.
        if loaded && seeking.is_none() && command.seek_id != applied_seek {
            let target = Duration::from_millis(command.seek_ms);
            if player.seek(target, command.seek_exact) {
                seeking = Some(Instant::now());
                applied_seek = command.seek_id;
                position = target;
                refused = None;
                remake = false;
                if ended {
                    ended = false;
                    player.set_state(if command.paused { PAUSED } else { PLAYING });
                }
            } else {
                let since = match refused {
                    Some((seek_id, since)) if seek_id == command.seek_id => since,
                    _ => refused.insert((command.seek_id, Instant::now())).1,
                };
                if since.elapsed() >= SEEK_RETRY {
                    log::warn!(
                        "Viewer media worker: the player refused a seek to {} ms",
                        command.seek_ms
                    );
                    applied_seek = command.seek_id;
                    refused = None;
                }
            }
        }
        if resized.is_some_and(|at| at.elapsed() >= RESIZE_SETTLE) {
            resized = None;
            player.set_output_caps(&caps(command.width, command.height));
            remake = true;
        }
        let held = command.paused && !ended && loaded && seeking.is_none();
        if remake && held && command.seek_id == applied_seek {
            remake = false;
            let bounds = [command.width, command.height].map(bound);
            if outgrown(size, shown_size, bounds) {
                let at = player.position().unwrap_or(position);
                if player.seek(at, true) {
                    seeking = Some(Instant::now());
                    position = at;
                    // The same instant again, and its buffer may be at the same address.
                    shown = (0, 0);
                }
            }
        }
        let started = Instant::now();
        // A paused sink hands its frame over again: send it once.
        let still = command.paused || ended;
        let pulled = player.pull(PULL_TIMEOUT, still);
        let again = pulled.is_some();
        if let Some(sample) = pulled.filter(|sample| sample.identity() != shown) {
            shown = sample.identity();
            // Straight from the decoder's buffer: a copy of each frame costs milliseconds.
            let (sent, _) = sample
                .read(MAX_SIDE, |width, height, pixels| {
                    shown_size = [width, height];
                    let (width, height) = (width.to_le_bytes(), height.to_le_bytes());
                    packet(FRAME, &[&width, &height, pixels], &mut output)
                })
                .map_err(io::Error::other)?;
            sent?;
            size = player.source_size().map_or(shown_size, |source| {
                as_shown(source, (shown_size[0], shown_size[1]))
            });
        } else if started.elapsed() < PULL_TIMEOUT / 4 {
            // Nothing new at once: paused, sound alone, or a sink not started yet.
            let busy = !loaded || resized.is_some() || refused.is_some() || seeking.is_some();
            let rest = REPORT_INTERVAL.saturating_sub(last_report.elapsed());
            if still && !busy && (again || ended || size == [0; 2]) {
                // Nothing will change but by a command.
                awaited = commands.recv_timeout(rest).ok();
            } else {
                std::thread::sleep(PULL_TIMEOUT);
            }
        }
        if last_report.elapsed() >= REPORT_INTERVAL {
            last_report = Instant::now();
            let duration = player.duration();
            position = if ended {
                duration.unwrap_or(position)
            } else if seeking.is_some() {
                // The player answers with a position from before the seek, or none.
                position
            } else {
                player.position().unwrap_or(position)
            };
            let status = match () {
                _ if ended => MEDIA_ENDED,
                _ if !loaded => MEDIA_LOADING,
                _ if command.paused => MEDIA_PAUSED,
                _ => MEDIA_PLAYING,
            };
            let millis = |time: Duration| time.as_millis() as u64;
            report(
                status,
                millis(position),
                duration.map_or(0, millis),
                size,
                applied_seek,
                &mut output,
            )?;
        }
    }
}
