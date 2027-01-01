//! A playbin3 with an app sink, shared by hover videos and the Viewer player. Only
//! workers use it: a decoder can end its own process, never Oxyde.
use crate::models::CommandError;
use image::RgbaImage;
use library::{gst, GError, Gst, MapInfo, Object, Value};
use std::ffi::{c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

mod library;

// GstState.
/// Worker side: initializing GStreamer scans the plugins that changed and writes the
/// registry the sandbox names.
pub(super) fn refresh_registry() -> std::io::Result<()> {
    gst()
        .map(|_| ())
        .ok_or_else(|| std::io::Error::other("GStreamer unavailable"))
}

pub(super) const READY: i32 = 2;
pub(super) const PAUSED: i32 = 3;
pub(super) const PLAYING: i32 = 4;
const NULL: i32 = 1;
const STATE_CHANGE_FAILURE: i32 = 0;
// GstMessageType: extended types share bits with the basic ones.
const MESSAGE_EOS: u32 = 1 << 0;
const MESSAGE_ERROR: u32 = 1 << 1;
const MESSAGE_ELEMENT: u32 = 1 << 15;
const MESSAGE_ASYNC_DONE: u32 = 1 << 21;
const MESSAGE_STREAMS_SELECTED: u32 = (1 << 31) + 5;
// GstStreamType, GstFormat, GstSeekFlags (flush, accurate, key unit, nearest), GstMapFlags.
const STREAM_AUDIO: u32 = 1 << 1;
const STREAM_VIDEO: u32 = 1 << 2;
const TIME: i32 = 3;
const SEEK: i32 = 1 | 4 | 32 | 64;
const SEEK_EXACT: i32 = 1 | 2;
/// Flush, to the key frame at or before the position.
const SEEK_KEY_BEFORE: i32 = 1 | 4 | 32;
const MAP_READ: u32 = 1;
const INT: usize = 6 << 2;
const UINT: usize = 7 << 2;
const DOUBLE: usize = 15 << 2;
const STRING: usize = 16 << 2;
/// Software decoders and converters otherwise start a thread per core, each decoder
/// thread holding frames: 760 MiB for a 4K HEVC video on 32 cores, beyond the worker's
/// memory, where allocations then fail into corrupted pictures and errors. With four,
/// FFmpeg decodes that video at 85 frames a second in 280 MiB.
const THREADS: u32 = 4;

/// A GStreamer object, released when dropped.
struct Owned(&'static Gst, Object);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the pointer came with a reference this value owns.
        unsafe { (self.0.gst_object_unref)(self.1) }
    }
}

fn error_text(gst: &Gst, error: *mut GError, fallback: &str) -> String {
    if error.is_null() {
        return fallback.into();
    }
    // SAFETY: an error GStreamer handed over, freed once read.
    unsafe {
        let message = CStr::from_ptr((*error).message)
            .to_string_lossy()
            .into_owned();
        (gst.g_error_free)(error);
        message
    }
}

/// playbin3's `element-setup`: bounds the threads of each element it adds, decoders
/// included, while they are still stopped.
unsafe extern "C" fn limit_threads(_player: Object, element: Object, _data: *mut c_void) {
    let Some(gst) = gst() else { return };
    // SAFETY: a live element, whose instance starts with its class (G_OBJECT_GET_CLASS).
    unsafe {
        let class = *element.cast::<*mut c_void>();
        for name in [c"max-threads", c"n-threads"] {
            let property = (gst.g_object_class_find_property)(class, name.as_ptr());
            if property.is_null() || !matches!((*property).value_type, INT | UINT) {
                continue;
            }
            let mut value = Value {
                kind: 0,
                data: [0; 2],
            };
            (gst.g_value_init)(&mut value, (*property).value_type);
            if (*property).value_type == INT {
                (gst.g_value_set_int)(&mut value, THREADS as c_int);
            } else {
                (gst.g_value_set_uint)(&mut value, THREADS);
            }
            (gst.g_object_set_property)(element, name.as_ptr(), &value);
            (gst.g_value_unset)(&mut value);
        }
    }
}

/// A pipeline may come back with a warning about an optional element.
fn forget_warning(gst: &Gst, error: &mut *mut GError) {
    if !error.is_null() {
        // SAFETY: an error GStreamer handed over, released once.
        unsafe { (gst.g_error_free)(*error) };
        *error = std::ptr::null_mut();
    }
}

/// What the pipeline posted since the last look.
#[derive(Default)]
pub(super) struct Events {
    pub error: Option<String>,
    pub ended: bool,
    /// A state change, or a seek, has completed.
    pub settled: bool,
    /// Once playbin3 has chosen its streams, whether one of them is a video.
    pub video: Option<bool>,
    /// Codecs and rates of the selected streams, read from their caps.
    pub info: Option<crate::platform::MediaInfo>,
    /// Streams decodebin3 found no decoder for, and their codecs: playbin3 leaves
    /// them out of the selected streams.
    pub missing: crate::platform::MediaInfo,
}

/// Codec name of a compressed stream's caps, as `MediaInfo` lists it.
pub(super) fn codec_name(
    media_type: &str,
    mpeg_version: Option<i32>,
    layer: Option<i32>,
) -> Option<&'static str> {
    Some(match media_type {
        "video/x-h264" => "H.264",
        "video/x-h265" => "HEVC",
        "video/x-vp8" => "VP8",
        "video/x-vp9" => "VP9",
        "video/x-av1" => "AV1",
        "video/x-divx" | "video/x-xvid" => "MPEG-4",
        "video/mpeg" => match mpeg_version? {
            4 => "MPEG-4",
            2 => "MPEG-2",
            1 => "MPEG-1",
            _ => return None,
        },
        "video/x-wmv" => "WMV",
        "video/x-prores" => "ProRes",
        "image/jpeg" => "MJPEG",
        "video/x-theora" => "Theora",
        "audio/mpeg" => match (mpeg_version?, layer) {
            (2 | 4, _) => "AAC",
            (1, Some(3) | None) => "MP3",
            (1, Some(2)) => "MP2",
            _ => return None,
        },
        "audio/x-ac3" => "AC-3",
        "audio/x-eac3" => "E-AC-3",
        "audio/x-opus" => "Opus",
        "audio/x-vorbis" => "Vorbis",
        "audio/x-flac" => "FLAC",
        "audio/x-raw" => "PCM",
        "audio/x-dts" => "DTS",
        "audio/x-wma" => "WMA",
        "audio/x-alac" => "ALAC",
        "audio/x-true-hd" => "TrueHD",
        _ => return None,
    })
}

/// Adds the stream a `missing-plugin` message lacks a decoder for to `missing`, as a
/// `MISSING_VIDEO` or `MISSING_AUDIO` flag and its codec; other element messages
/// change nothing.
///
/// # Safety
/// `message` is a live element message.
unsafe fn missing_decoder(
    gst: &Gst,
    message: *mut library::Message,
    missing: &mut crate::platform::MediaInfo,
) {
    use super::viewer_media::{audio_codec_index, video_codec_index, MISSING_AUDIO, MISSING_VIDEO};
    let text = |pointer: *const std::ffi::c_char| {
        (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) })
    };
    // SAFETY: the message owns its structure and the caps it holds, read in place.
    unsafe {
        let structure = (gst.gst_message_get_structure)(message);
        if structure.is_null()
            || text((gst.gst_structure_get_name)(structure)) != Some(c"missing-plugin")
            || text((gst.gst_structure_get_string)(structure, c"type".as_ptr())) != Some(c"decoder")
        {
            return;
        }
        let detail = (gst.gst_structure_get_value)(structure, c"detail".as_ptr());
        if detail.is_null() || (*detail).kind != (gst.gst_caps_get_type)() {
            return;
        }
        let caps = (gst.gst_value_get_caps)(detail);
        let first = if caps.is_null() {
            caps
        } else {
            (gst.gst_caps_get_structure)(caps, 0)
        };
        let Some(media_type) = (!first.is_null())
            .then(|| text((gst.gst_structure_get_name)(first)))
            .flatten()
        else {
            return;
        };
        let media_type = media_type.to_string_lossy();
        let int = |field: &CStr| {
            let mut value = 0;
            ((gst.gst_structure_get_int)(first, field.as_ptr(), &mut value) != 0).then_some(value)
        };
        let codec = codec_name(&media_type, int(c"mpegversion"), int(c"layer"));
        if media_type.starts_with("video/") || media_type.starts_with("image/") {
            missing.missing_decoders |= MISSING_VIDEO;
            if missing.video_codec == 0 {
                missing.video_codec = codec.map_or(0, video_codec_index);
            }
        } else if media_type.starts_with("audio/") {
            missing.missing_decoders |= MISSING_AUDIO;
            if missing.audio_codec == 0 {
                missing.audio_codec = codec.map_or(0, audio_codec_index);
            }
        }
    }
}

/// Reads one selected stream's caps into `info`.
///
/// # Safety
/// `stream` is a live `GstStream`.
unsafe fn describe_stream(gst: &Gst, stream: Object, info: &mut crate::platform::MediaInfo) {
    use super::viewer_media::{audio_codec_index, video_codec_index};
    // SAFETY: the caller's live stream; the caps reference is released below.
    unsafe {
        let kind = (gst.gst_stream_get_stream_type)(stream);
        let caps = (gst.gst_stream_get_caps)(stream);
        if caps.is_null() {
            return;
        }
        let structure = (gst.gst_caps_get_structure)(caps, 0);
        let name = (!structure.is_null())
            .then(|| (gst.gst_structure_get_name)(structure))
            .filter(|name| !name.is_null());
        if let Some(name) = name {
            let media_type = CStr::from_ptr(name).to_string_lossy();
            let int = |field: &CStr| {
                let mut value = 0;
                ((gst.gst_structure_get_int)(structure, field.as_ptr(), &mut value) != 0)
                    .then_some(value)
            };
            let codec = codec_name(&media_type, int(c"mpegversion"), int(c"layer"));
            if kind & STREAM_VIDEO != 0 && info.video_codec == 0 {
                info.video_codec = codec.map_or(0, video_codec_index);
                let (mut numerator, mut denominator) = (0, 0);
                if (gst.gst_structure_get_fraction)(
                    structure,
                    c"framerate".as_ptr(),
                    &mut numerator,
                    &mut denominator,
                ) != 0
                    && numerator > 0
                    && denominator > 0
                {
                    info.frame_rate_milli = (i64::from(numerator) * 1000 / i64::from(denominator))
                        .clamp(0, 1_000_000) as u32;
                }
            } else if kind & STREAM_AUDIO != 0 && info.audio_codec == 0 {
                info.audio_codec = codec.map_or(0, audio_codec_index);
                info.sample_rate = int(c"rate")
                    .filter(|rate| (1..=1_000_000).contains(rate))
                    .unwrap_or(0) as u32;
                info.channels = int(c"channels")
                    .filter(|channels| (1..=255).contains(channels))
                    .unwrap_or(0) as u8;
            }
        }
        (gst.gst_mini_object_unref)(caps);
    }
}

/// A decoded frame, released when dropped.
pub(super) struct Sample(&'static Gst, Object);

impl Drop for Sample {
    fn drop(&mut self) {
        // SAFETY: the reference the pull returned.
        unsafe { (self.0.gst_mini_object_unref)(self.1) }
    }
}

impl Sample {
    /// A BGRA copy within `side` pixels, and its timestamp when it has one.
    pub(super) fn image(&self, side: u32) -> Result<(RgbaImage, Option<Duration>), CommandError> {
        let (image, at) = self.read(side, |width, height, pixels| {
            RgbaImage::from_raw(width, height, pixels.to_vec())
        })?;
        let image = image.ok_or_else(|| CommandError::Other("Invalid video frame".into()))?;
        Ok((image, at))
    }

    /// What `read` makes of the width, the height and the BGRA pixels, within `side` each
    /// way and not copied, and the frame's timestamp when it has one.
    pub(super) fn read<T>(
        &self,
        side: u32,
        read: impl FnOnce(u32, u32, &[u8]) -> T,
    ) -> Result<(T, Option<Duration>), CommandError> {
        let gst = self.0;
        let invalid = || CommandError::Other("Invalid video frame".into());
        // SAFETY: a live sample; the buffer is mapped for reading and unmapped below.
        unsafe {
            let structure = (gst.gst_caps_get_structure)((gst.gst_sample_get_caps)(self.1), 0);
            let buffer = (gst.gst_sample_get_buffer)(self.1);
            let (mut width, mut height) = (0, 0);
            if structure.is_null()
                || buffer.is_null()
                || (gst.gst_structure_get_int)(structure, c"width".as_ptr(), &mut width) == 0
                || (gst.gst_structure_get_int)(structure, c"height".as_ptr(), &mut height) == 0
                || !(1..=side as i32).contains(&width)
                || !(1..=side as i32).contains(&height)
            {
                return Err(invalid());
            }
            let length = width as usize * height as usize * 4;
            let pts = ((*buffer).pts != u64::MAX).then(|| Duration::from_nanos((*buffer).pts));
            let mut map: MapInfo = std::mem::zeroed();
            if (gst.gst_buffer_map)(buffer, &mut map, MAP_READ) == 0 {
                return Err(invalid());
            }
            // BGRA rows of four-byte pixels are never padded.
            let result = (map.size == length && !map.data.is_null()).then(|| {
                let pixels = std::slice::from_raw_parts(map.data, length);
                read(width as u32, height as u32, pixels)
            });
            (gst.gst_buffer_unmap)(buffer, &mut map);
            Ok((result.ok_or_else(invalid)?, pts))
        }
    }

    /// Identifies the frame: a paused sink hands the same one over again, and pools
    /// reuse buffers, so their address alone could stand for a later frame.
    pub(super) fn identity(&self) -> (usize, u64) {
        // SAFETY: a live sample.
        unsafe {
            let buffer = (self.0.gst_sample_get_buffer)(self.1);
            (
                buffer as usize,
                if buffer.is_null() { 0 } else { (*buffer).pts },
            )
        }
    }
}

/// playbin3 playing a file into an app sink named `frames`.
pub(super) struct Player {
    gst: &'static Gst,
    pipeline: Owned,
    sink: Owned,
    bus: Owned,
    /// The output's capsfilters named `filmed` and `size`, when it has them.
    sizes: [Option<Owned>; 2],
    /// The output's first element named `source`, which receives decoded frames.
    source: Option<Owned>,
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: a live pipeline; NULL releases its decoders and threads.
        unsafe { (self.gst.gst_element_set_state)(self.pipeline.1, NULL) };
    }
}

impl Player {
    /// `player` describes playbin3, `output` the video sink bin; `state` starts it.
    pub(super) fn open(
        path: &Path,
        player: &CStr,
        output: &CStr,
        state: i32,
    ) -> Result<Self, CommandError> {
        let gst =
            gst().ok_or_else(|| CommandError::Other("Media playback needs GStreamer".into()))?;
        let name = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| CommandError::Other("Invalid media path".into()))?;
        let mut error = std::ptr::null_mut();
        // SAFETY: valid strings; every returned object is checked, then owned.
        unsafe {
            let pipeline = (gst.gst_parse_launch)(player.as_ptr(), &mut error);
            if pipeline.is_null() {
                return Err(CommandError::Other(error_text(
                    gst,
                    error,
                    "Cannot build the media pipeline",
                )));
            }
            let pipeline = Owned(gst, pipeline);
            forget_warning(gst, &mut error);
            let handler: unsafe extern "C" fn(Object, Object, *mut c_void) = limit_threads;
            (gst.g_signal_connect_data)(
                pipeline.1,
                c"element-setup".as_ptr(),
                handler as *const c_void,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
            );
            let output = (gst.gst_parse_bin_from_description)(output.as_ptr(), 1, &mut error);
            if output.is_null() {
                (gst.gst_element_set_state)(pipeline.1, NULL);
                return Err(CommandError::Other(error_text(
                    gst,
                    error,
                    "Cannot build the video output",
                )));
            }
            forget_warning(gst, &mut error);
            let sink = (gst.gst_bin_get_by_name)(output, c"frames".as_ptr());
            let sizes =
                [c"filmed", c"size"].map(|name| (gst.gst_bin_get_by_name)(output, name.as_ptr()));
            let source = (gst.gst_bin_get_by_name)(output, c"source".as_ptr());
            // The bin's floating reference goes to playbin3, which owns it from here.
            let mut value = Value {
                kind: 0,
                data: [0; 2],
            };
            (gst.g_value_init)(&mut value, (gst.gst_element_get_type)());
            (gst.g_value_set_object)(&mut value, output);
            (gst.g_object_set_property)(pipeline.1, c"video-sink".as_ptr(), &value);
            (gst.g_value_unset)(&mut value);
            let bus = (gst.gst_element_get_bus)(pipeline.1);
            if sink.is_null() || bus.is_null() {
                for object in [sink, bus, source]
                    .into_iter()
                    .chain(sizes)
                    .filter(|object| !object.is_null())
                {
                    (gst.gst_object_unref)(object);
                }
                return Err(CommandError::Other("Incomplete media pipeline".into()));
            }
            let player = Self {
                gst,
                sink: Owned(gst, sink),
                bus: Owned(gst, bus),
                sizes: sizes.map(|size| (!size.is_null()).then(|| Owned(gst, size))),
                source: (!source.is_null()).then(|| Owned(gst, source)),
                pipeline,
            };
            let uri = (gst.gst_filename_to_uri)(name.as_ptr(), &mut error);
            if uri.is_null() {
                return Err(CommandError::Other(error_text(
                    gst,
                    error,
                    "Invalid media path",
                )));
            }
            let mut value = Value {
                kind: 0,
                data: [0; 2],
            };
            (gst.g_value_init)(&mut value, STRING);
            (gst.g_value_set_string)(&mut value, uri);
            (gst.g_object_set_property)(player.pipeline.1, c"uri".as_ptr(), &value);
            (gst.g_value_unset)(&mut value);
            (gst.g_free)(uri.cast());
            if !player.set_state(state) {
                return Err(CommandError::Other(
                    player
                        .events()
                        .error
                        .unwrap_or_else(|| "Cannot play the media".into()),
                ));
            }
            Ok(player)
        }
    }

    pub(super) fn set_state(&self, state: i32) -> bool {
        // SAFETY: a live pipeline.
        unsafe { (self.gst.gst_element_set_state)(self.pipeline.1, state) != STATE_CHANGE_FAILURE }
    }

    /// Every pending message, sorted by its exact type: a filtered pop for the end of
    /// stream would also take stream lists, whose extended type shares its bit.
    pub(super) fn events(&self) -> Events {
        let gst = self.gst;
        let mut events = Events::default();
        // SAFETY: a live bus; each message and stream is released once read.
        unsafe {
            loop {
                let message = (gst.gst_bus_pop)(self.bus.1);
                if message.is_null() {
                    return events;
                }
                match (*message).kind {
                    MESSAGE_ERROR if events.error.is_none() => {
                        let (mut error, mut debug) = (std::ptr::null_mut(), std::ptr::null_mut());
                        (gst.gst_message_parse_error)(message, &mut error, &mut debug);
                        (gst.g_free)(debug.cast());
                        events.error = Some(error_text(gst, error, "Media decoding failed"));
                    }
                    MESSAGE_EOS => events.ended = true,
                    MESSAGE_ELEMENT => missing_decoder(gst, message, &mut events.missing),
                    MESSAGE_ASYNC_DONE => events.settled = true,
                    MESSAGE_STREAMS_SELECTED => {
                        let mut video = false;
                        let mut info = crate::platform::MediaInfo::default();
                        for index in 0..(gst.gst_message_streams_selected_get_size)(message) {
                            let stream =
                                (gst.gst_message_streams_selected_get_stream)(message, index);
                            if stream.is_null() {
                                continue;
                            }
                            video |= (gst.gst_stream_get_stream_type)(stream) & STREAM_VIDEO != 0;
                            describe_stream(gst, stream, &mut info);
                            (gst.gst_object_unref)(stream);
                        }
                        events.video = Some(video);
                        events.info = Some(info);
                    }
                    _ => {}
                }
                (gst.gst_mini_object_unref)(message.cast());
            }
        }
    }

    /// The next frame within `timeout`; a paused sink gives its preroll frame.
    pub(super) fn pull(&self, timeout: Duration, paused: bool) -> Option<Sample> {
        let nanoseconds = timeout.as_nanos() as u64;
        // SAFETY: a live app sink; the returned reference goes to `Sample`.
        let sample = unsafe {
            if paused {
                (self.gst.gst_app_sink_try_pull_preroll)(self.sink.1, nanoseconds)
            } else {
                (self.gst.gst_app_sink_try_pull_sample)(self.sink.1, nanoseconds)
            }
        };
        (!sample.is_null()).then(|| Sample(self.gst, sample))
    }

    pub(super) fn position(&self) -> Option<Duration> {
        let mut nanoseconds = 0;
        // SAFETY: a live pipeline and a writable integer.
        let known = unsafe {
            (self.gst.gst_element_query_position)(self.pipeline.1, TIME, &mut nanoseconds)
        } != 0;
        (known && nanoseconds >= 0).then(|| Duration::from_nanos(nanoseconds as u64))
    }

    pub(super) fn duration(&self) -> Option<Duration> {
        let mut nanoseconds = 0;
        // SAFETY: a live pipeline and a writable integer.
        let known = unsafe {
            (self.gst.gst_element_query_duration)(self.pipeline.1, TIME, &mut nanoseconds)
        } != 0;
        (known && nanoseconds > 0).then(|| Duration::from_nanos(nanoseconds as u64))
    }

    /// To the key frame at or before the position, as thumbnails need: an accurate
    /// seek decoded up to four times longer on 4K HEVC drone footage.
    pub(super) fn seek_key_before(&self, position: Duration) -> bool {
        let nanoseconds = i64::try_from(position.as_nanos()).unwrap_or(i64::MAX);
        // SAFETY: a live pipeline.
        unsafe {
            (self.gst.gst_element_seek_simple)(self.pipeline.1, TIME, SEEK_KEY_BEFORE, nanoseconds)
                != 0
        }
    }

    /// To the nearest key frame, as a progress bar drag needs, or to the position itself,
    /// which decodes from the key frame before it.
    pub(super) fn seek(&self, position: Duration, exact: bool) -> bool {
        let flags = if exact { SEEK_EXACT } else { SEEK };
        let nanoseconds = i64::try_from(position.as_nanos()).unwrap_or(i64::MAX);
        // SAFETY: a live pipeline.
        unsafe {
            (self.gst.gst_element_seek_simple)(self.pipeline.1, TIME, flags, nanoseconds) != 0
        }
    }

    /// The decoded picture's display size, square pixels: stable while the output is
    /// scaled, unlike the frames, whose rounding would move the Viewer's layout.
    pub(super) fn source_size(&self) -> Option<(u32, u32)> {
        let source = self.source.as_ref()?;
        let gst = self.gst;
        // SAFETY: a live element; the pad and caps references are released below.
        unsafe {
            let pad = (gst.gst_element_get_static_pad)(source.1, c"sink".as_ptr());
            if pad.is_null() {
                return None;
            }
            let caps = (gst.gst_pad_get_current_caps)(pad);
            (gst.gst_object_unref)(pad);
            if caps.is_null() {
                return None;
            }
            let structure = (gst.gst_caps_get_structure)(caps, 0);
            let (mut width, mut height, mut numerator, mut denominator) = (0, 0, 1, 1);
            let known = !structure.is_null()
                && (gst.gst_structure_get_int)(structure, c"width".as_ptr(), &mut width) != 0
                && (gst.gst_structure_get_int)(structure, c"height".as_ptr(), &mut height) != 0;
            if known
                && (gst.gst_structure_get_fraction)(
                    structure,
                    c"pixel-aspect-ratio".as_ptr(),
                    &mut numerator,
                    &mut denominator,
                ) == 0
            {
                (numerator, denominator) = (1, 1);
            }
            (gst.gst_mini_object_unref)(caps);
            if !known || width <= 0 || height <= 0 || numerator <= 0 || denominator <= 0 {
                return None;
            }
            let width = (i64::from(width) * i64::from(numerator) / i64::from(denominator))
                .clamp(1, i64::from(u32::MAX));
            Some((width as u32, height as u32))
        }
    }

    /// playbin3's linear gain, 1.0 being the file's own level.
    pub(super) fn set_volume(&self, volume: f64) {
        let gst = self.gst;
        // SAFETY: a live pipeline and a double property of playbin3.
        unsafe {
            let mut value = Value {
                kind: 0,
                data: [0; 2],
            };
            (gst.g_value_init)(&mut value, DOUBLE);
            (gst.g_value_set_double)(&mut value, volume);
            (gst.g_object_set_property)(self.pipeline.1, c"volume".as_ptr(), &value);
            (gst.g_value_unset)(&mut value);
        }
    }

    /// Replaces the caps of the `filmed` and `size` capsfilters, which renegotiates the
    /// scalers.
    pub(super) fn set_output_caps(&self, caps: &[CString; 2]) {
        for (filter, caps) in self.sizes.iter().zip(caps) {
            if let Some(filter) = filter {
                self.set_caps(filter, caps);
            }
        }
    }

    fn set_caps(&self, filter: &Owned, caps: &CStr) {
        let gst = self.gst;
        // SAFETY: valid caps text; the value holds its own reference, released below.
        unsafe {
            let caps = (gst.gst_caps_from_string)(caps.as_ptr());
            if caps.is_null() {
                return;
            }
            let mut value = Value {
                kind: 0,
                data: [0; 2],
            };
            (gst.g_value_init)(&mut value, (gst.gst_caps_get_type)());
            (gst.g_value_set_boxed)(&mut value, caps);
            (gst.g_object_set_property)(filter.1, c"caps".as_ptr(), &value);
            (gst.g_value_unset)(&mut value);
            (gst.gst_mini_object_unref)(caps);
        }
    }
}
