//! System-codec A/V playback in the same bounded, kill-on-close job as previews.
//! The worker owns its passive video surface and an IMFMediaEngine presenting
//! synchronized audio and video into it.
use super::windows_preview_worker::Worker;
use super::{
    decode_media_report, encode_media_report, ViewerMediaCommand, ViewerMediaControl, MEDIA_ENDED,
    MEDIA_FAILED, MEDIA_PAUSED, MEDIA_PLAYING, MEDIA_REPORT_BYTES,
};
use std::{
    io::{self, BufRead, Read, Write},
    os::windows::io::AsRawHandle,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{implement, w},
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, PAINTSTRUCT},
        Media::MediaFoundation::*,
        System::LibraryLoader::GetModuleHandleW,
        System::Pipes::PeekNamedPipe,
        UI::WindowsAndMessaging::*,
    },
};

mod info;

const DEADLINE: Duration = Duration::from_secs(15);
/// A source not on this disk (OneDrive, a slow share) may take longer to give its metadata.
const LOAD_DEADLINE: Duration = Duration::from_secs(60);
/// Each report is followed by the last seek the worker applied, as on Linux.
const REPORT_FRAME: usize = MEDIA_REPORT_BYTES + 4;

fn report_frame(report: [u8; MEDIA_REPORT_BYTES], applied_seek: u32) -> [u8; REPORT_FRAME] {
    let mut frame = [0; REPORT_FRAME];
    frame[..MEDIA_REPORT_BYTES].copy_from_slice(&report);
    frame[MEDIA_REPORT_BYTES..].copy_from_slice(&applied_seek.to_le_bytes());
    frame
}

pub(super) fn supervise(path: &Path, control: &ViewerMediaControl) -> io::Result<()> {
    supervise_in(&std::env::current_exe()?, path, control)
}

fn supervise_in(executable: &Path, path: &Path, control: &ViewerMediaControl) -> io::Result<()> {
    if control.is_cancelled() {
        return Ok(());
    }
    control.register_supervisor();
    let mut command = Command::new(executable);
    command
        .arg(oxyde_preview_protocol::modes::PREVIEW_FLAG)
        .arg("viewer-media")
        .arg(path);
    let (mut worker, mut output, mut input) =
        Worker::start_duplex_checked(command, 1024 * 1024 * 1024, &|| {
            if control.is_cancelled() {
                Err(io::Error::from(io::ErrorKind::Interrupted))
            } else {
                Ok(())
            }
        })?;
    let mut previous = None;
    let mut heartbeat = Instant::now();
    let mut pending: Vec<u8> = Vec::new();
    loop {
        if control.is_cancelled() {
            return Ok(());
        }
        super::windows_resource_pressure::check()?;
        let command = *control
            .command
            .lock()
            .map_err(|_| io::Error::other("Media control poisoned"))?;
        if previous != Some(command) {
            serde_json::to_writer(&mut input, &command)?;
            input.write_all(b"\n")?;
            input.flush()?;
            previous = Some(command);
        }
        let mut available = 0;
        unsafe {
            PeekNamedPipe(
                HANDLE(output.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        }
        .map_err(native)?;
        if available > 0 {
            let mut bytes = [0; REPORT_FRAME * 8];
            let amount = output.read(&mut bytes[..(available as usize).min(REPORT_FRAME * 8)])?;
            pending.extend_from_slice(&bytes[..amount]);
            while pending.len() >= REPORT_FRAME {
                let report: [u8; MEDIA_REPORT_BYTES] = pending[..MEDIA_REPORT_BYTES]
                    .try_into()
                    .expect("report length");
                let seek_id = u32::from_le_bytes(
                    pending[MEDIA_REPORT_BYTES..REPORT_FRAME]
                        .try_into()
                        .expect("seek length"),
                );
                pending.drain(..REPORT_FRAME);
                if report[0] == super::viewer_media::MEDIA_INFO {
                    let info = super::viewer_media::decode_media_info(&report)
                        .ok_or_else(|| io::Error::other("Invalid media worker info"))?;
                    control.set_info(info);
                    continue;
                }
                let (status, position, duration, dimensions) = decode_media_report(&report)
                    .ok_or_else(|| io::Error::other("Invalid media worker status"))?;
                control.status.store(status, Ordering::Release);
                // A position from before the latest seek would pull the progress bar back.
                if seek_id == command.seek_id {
                    control.position_ms.store(position, Ordering::Release);
                }
                control.duration_ms.store(duration, Ordering::Release);
                control.video_dimensions.store(
                    (u64::from(dimensions[0]) << 32) | u64::from(dimensions[1]),
                    Ordering::Release,
                );
                if status == MEDIA_FAILED {
                    return Err(io::Error::other("System codecs could not play the media"));
                }
            }
            heartbeat = Instant::now();
        }
        if heartbeat.elapsed() > DEADLINE {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Media worker stopped responding",
            ));
        }
        if worker.child.try_wait()?.is_some() {
            return Err(io::Error::other("Media worker exited"));
        }
        super::windows_resource_pressure::check_worker(HANDLE(worker.child.as_raw_handle()))?;
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

fn native(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

#[implement(IMFMediaEngineNotify)]
struct EngineEvents {
    status: Arc<AtomicU8>,
    metadata: Arc<AtomicBool>,
}
impl IMFMediaEngineNotify_Impl for EngineEvents_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        let event = MF_MEDIA_ENGINE_EVENT(event as i32);
        let status = match event {
            MF_MEDIA_ENGINE_EVENT_PLAYING => Some(MEDIA_PLAYING),
            MF_MEDIA_ENGINE_EVENT_PAUSE => Some(MEDIA_PAUSED),
            MF_MEDIA_ENGINE_EVENT_ENDED => Some(MEDIA_ENDED),
            MF_MEDIA_ENGINE_EVENT_ERROR | MF_MEDIA_ENGINE_EVENT_ABORT => Some(MEDIA_FAILED),
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => {
                self.metadata.store(true, Ordering::Release);
                None
            }
            _ => None,
        };
        if let Some(status) = status {
            self.status.store(status, Ordering::Release);
        }
        Ok(())
    }
}

/// Media Foundation stays started for the engine's whole lifetime.
struct Platform;
impl Platform {
    fn start() -> io::Result<Self> {
        unsafe { MFStartup(MF_SDK_VERSION << 16 | MF_API_VERSION, MFSTARTUP_FULL) }
            .map_err(native)?;
        Ok(Self)
    }
}
impl Drop for Platform {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

struct Engine {
    engine: IMFMediaEngine,
    extended: IMFMediaEngineEx,
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}
impl Engine {
    /// Windows resolves the source and chooses its installed audio/video codecs.
    /// The engine presents directly into the passive surface (HWND mode).
    fn create(path: &Path, surface: HWND, events: IMFMediaEngineNotify) -> io::Result<Self> {
        use windows::core::Interface;
        unsafe {
            let factory: IMFMediaEngineClassFactory =
                windows::Win32::System::Com::CoCreateInstance(
                    &CLSID_MFMediaEngineClassFactory,
                    None,
                    windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                )
                .map_err(native)?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2).map_err(native)?;
            let attributes =
                attributes.ok_or_else(|| io::Error::other("Missing media engine attributes"))?;
            attributes
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &events)
                .map_err(native)?;
            attributes
                .SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, surface.0 as usize as u64)
                .map_err(native)?;
            let engine = factory
                // Real-time mode targets low-latency communication streams. File
                // playback after seeks could leave its video renderer frozen.
                .CreateInstance(0, &attributes)
                .map_err(native)?;
            let extended: IMFMediaEngineEx = engine.cast().map_err(native)?;
            let engine = Self { engine, extended };
            // Playback starts once metadata is loaded, after any resume seek.
            let source = windows::core::BSTR::from_wide(&crate::utils::path_text::hstring(path)?);
            match super::windows_mirrored_video::open(path) {
                Some(stream) => engine
                    .extended
                    .EnableHorizontalMirrorMode(true)
                    .and_then(|()| engine.extended.SetSourceFromByteStream(&stream, &source)),
                None => engine.engine.SetSource(&source),
            }
            .map_err(native)?;
            Ok(engine)
        }
    }

    /// Position and duration in milliseconds; an unknown duration is zero.
    fn progress(&self) -> (u64, u64) {
        let milliseconds = |seconds: f64| {
            if seconds.is_finite() && seconds > 0.0 {
                (seconds * 1000.0) as u64
            } else {
                0
            }
        };
        unsafe {
            (
                milliseconds(self.engine.GetCurrentTime()),
                milliseconds(self.engine.GetDuration()),
            )
        }
    }

    fn place(&self, width: i32, height: i32) {
        let target = RECT {
            left: 0,
            top: 0,
            right: width.max(1),
            bottom: height.max(1),
        };
        unsafe {
            let _ = self.extended.UpdateVideoStream(None, Some(&target), None);
        }
    }
}

struct Surface(HWND);
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Set when Windows asks the surface to repaint; the engine then redraws the frame.
static REPAINT: AtomicBool = AtomicBool::new(false);

/// The video renderer owns every pixel of this surface. A GDI control class
/// (such as STATIC) paints its own background over the presented frames,
/// which leaves a stale image while audio continues.
unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
            // This popup lives in the worker, so disabled/transparent hit testing
            // cannot route input to the GPUI window on another thread. Post only
            // left-button input and motion to its owner, in physical client space.
            if let Ok(owner) = unsafe { GetWindow(hwnd, GW_OWNER) } {
                let mut position = POINT {
                    x: lparam.0 as i16 as i32,
                    y: (lparam.0 >> 16) as i16 as i32,
                };
                if unsafe { ClientToScreen(hwnd, &mut position) }.as_bool()
                    && unsafe {
                        windows::Win32::Graphics::Gdi::ScreenToClient(owner, &mut position)
                    }
                    .as_bool()
                {
                    let coordinates = LPARAM(
                        ((position.x as u16 as u32) | ((position.y as u16 as u32) << 16)) as isize,
                    );
                    let _ = unsafe { PostMessageW(Some(owner), message, wparam, coordinates) };
                }
            }
            LRESULT(0)
        }
        // No native context menu belongs to this display surface.
        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_CONTEXTMENU => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut paint) };
            let _ = unsafe { EndPaint(hwnd, &paint) };
            REPAINT.store(true, Ordering::Release);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub(super) fn surface_class() -> io::Result<windows::core::PCWSTR> {
    let class = w!("OxydeMediaSurface");
    let instance = unsafe { GetModuleHandleW(None) }.map_err(native)?;
    let description = WNDCLASSW {
        lpfnWndProc: Some(surface_proc),
        hInstance: instance.into(),
        // Without a class cursor, the last cursor shown (such as the pane
        // splitter's) would stay over the video.
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    };
    // A second registration in the same worker reports ERROR_CLASS_ALREADY_EXISTS.
    let _ = unsafe { RegisterClassW(&description) };
    Ok(class)
}

/// Keep the surface just above its owner: tooltips and hover previews owned
/// by the same window, shown before the video or reused while visible, must
/// stay above it. Its own overlays are owned by it and remain above.
fn lower_above_owner(surface: HWND, owner: HWND) {
    unsafe {
        let Ok(above) = GetWindow(owner, GW_HWNDPREV) else {
            return;
        };
        if above == surface {
            return;
        }
        // Only an owned window may be the insertion point: inserting after an
        // unrelated topmost window would make the surface topmost.
        let mut current = above;
        for _ in 0..8 {
            match GetWindow(current, GW_OWNER) {
                Ok(next) if next == owner => {
                    let _ = SetWindowPos(
                        surface,
                        Some(above),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                    return;
                }
                Ok(next) => current = next,
                Err(_) => return,
            }
        }
    }
}

fn create_surface(owner: HWND) -> io::Result<Surface> {
    let class = surface_class()?;
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!("Oxyde media surface"),
            // GPUI's composition is above child HWNDs. An enabled, nonactivating
            // owned popup displays video and explicitly routes pointer input.
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(owner),
            None,
            None,
            None,
        )
        .map(Surface)
        .map_err(native)
    }
}

/// A fixed-size JSON command carries only placement and playback controls.
fn read_command(reader: &mut impl BufRead) -> io::Result<Option<ViewerMediaCommand>> {
    let mut line = Vec::new();
    let count = reader.take(513).read_until(b'\n', &mut line)?;
    if count == 0 {
        return Ok(None);
    }
    if count > 512 || line.last() != Some(&b'\n') {
        return Err(io::Error::other("Invalid media command size"));
    }
    let command: ViewerMediaCommand = serde_json::from_slice(&line)?;
    if command.parent == 0
        || command
            .rect
            .iter()
            .any(|value| value.unsigned_abs() > 131_072)
        || command.rect[2] < 0
        || command.rect[3] < 0
        || command.volume > super::viewer_media::MAX_VOLUME
    {
        return Err(io::Error::other("Invalid media placement"));
    }
    Ok(Some(command))
}

pub(super) fn run(path: &Path) -> io::Result<()> {
    let _com = super::windows_com::ComApartment::mta_or_existing().map_err(native)?;
    let first = read_command(&mut io::stdin().lock())?
        .ok_or_else(|| io::Error::other("Missing media placement"))?;
    // Only ordinary local/UNC file paths reach the system codecs, never URLs.
    if !path.is_absolute() || !path.is_file() {
        return Err(io::Error::other("Invalid media source"));
    }
    let latest = Arc::new(Mutex::new(first));
    let closed = Arc::new(AtomicBool::new(false));
    let input_latest = latest.clone();
    let input_closed = closed.clone();
    let playback_thread = std::thread::current();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(command)) = read_command(&mut input) {
            if let Ok(mut value) = input_latest.lock() {
                *value = command;
                playback_thread.unpark();
            } else {
                break;
            }
        }
        input_closed.store(true, Ordering::Release);
        playback_thread.unpark();
    });
    unsafe {
        let surface = create_surface(HWND(first.parent as usize as *mut _))?;
        let _platform = Platform::start()?;
        let status = Arc::new(AtomicU8::new(0));
        let metadata = Arc::new(AtomicBool::new(false));
        let events: IMFMediaEngineNotify = EngineEvents {
            status: status.clone(),
            metadata: metadata.clone(),
        }
        .into();
        let player = Engine::create(path, surface.0, events)?;
        let mut applied = None;
        let mut applied_controls = 0;
        let started = Instant::now();
        let mut heartbeat = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        let mut output = io::stdout().lock();
        // The engine is created paused; the first command decides playback.
        let mut paused = true;
        let mut has_video = false;
        let mut checked_video = false;
        let mut applied_seek = 0;
        let mut applied_volume = None;
        // Read once the engine has opened the file, so a failed open reports first.
        // The headers are read on another thread: a slow share must not freeze the surface's input.
        let mut info_request: Option<std::sync::mpsc::Receiver<_>> = None;
        let mut info_sent = false;
        while !closed.load(Ordering::Acquire) {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let command = *latest
                .lock()
                .map_err(|_| io::Error::other("Media controls poisoned"))?;
            if command.parent != first.parent {
                return Err(io::Error::other("Media owner changed"));
            }
            if applied_volume != Some(command.volume) {
                // Linear, like the engine's own scale: 100 % is the file's level.
                let _ = player.engine.SetVolume(
                    f64::from(command.volume) / f64::from(super::viewer_media::MAX_VOLUME),
                );
                applied_volume = Some(command.volume);
            }
            let repaint = REPAINT.swap(false, Ordering::AcqRel);
            if !checked_video && metadata.load(Ordering::Acquire) {
                has_video = player.engine.HasVideo().as_bool();
                checked_video = true;
                // The placement may already be current; size the stream now.
                applied = None;
                let _ =
                    status.compare_exchange(0, MEDIA_PAUSED, Ordering::AcqRel, Ordering::Acquire);
            }
            // Dragging the track issues a seek per pointer move. Overlapping
            // SetCurrentTime calls can stall the video renderer while audio
            // continues, so apply only the latest target once a seek completes.
            if checked_video
                && command.seek_id != applied_seek
                && !player.engine.IsSeeking().as_bool()
            {
                player
                    .engine
                    .SetCurrentTime(command.seek_ms as f64 / 1000.0)
                    .map_err(native)?;
                applied_seek = command.seek_id;
                // Seeking after the end makes the media playable again.
                if status.load(Ordering::Acquire) == MEDIA_ENDED {
                    status.store(MEDIA_PAUSED, Ordering::Release);
                    paused = true;
                }
            }
            let value = status.load(Ordering::Acquire);
            if value == MEDIA_FAILED || (value == 0 && started.elapsed() > LOAD_DEADLINE) {
                output.write_all(&report_frame(
                    encode_media_report(MEDIA_FAILED, 0, 0, [0, 0]),
                    applied_seek,
                ))?;
                output.flush()?;
                return Err(io::Error::other("System media playback failed"));
            }
            let parent = HWND(first.parent as usize as *mut _);
            if !IsWindow(Some(parent)).as_bool() {
                break;
            }
            let [x, y, width, height] = command.rect;
            // Native resize can precede GPUI's next paint. Keep the passive surface
            // inside the current client even while its last layout is still queued.
            let mut client = RECT::default();
            GetClientRect(parent, &mut client).map_err(native)?;
            let right = x.saturating_add(width).min(client.right);
            let bottom = y.saturating_add(height).min(client.bottom);
            let x = x.max(client.left).min(client.right);
            let y = y.max(client.top).min(client.bottom);
            let width = (right - x).max(0);
            let height = (bottom - y).max(0);
            let mut origin = POINT { x, y };
            if !ClientToScreen(parent, &mut origin).as_bool() {
                return Err(io::Error::last_os_error());
            }
            let visible = command.visible
                && has_video
                && width > 0
                && height > 0
                && IsWindowVisible(parent).as_bool()
                && !IsIconic(parent).as_bool()
                && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(parent).as_bool();
            let placement = (origin.x, origin.y, width, height, visible);
            let controls = HWND(command.controls as usize as *mut _);
            let has_controls = command.controls != 0
                && IsWindow(Some(controls)).as_bool()
                && GetWindow(controls, GW_OWNER).ok() == Some(parent);
            let current_controls = if has_controls { command.controls } else { 0 };
            if applied != Some(placement) || applied_controls != current_controls {
                let visibility_changed = applied
                    .is_none_or(|previous: (i32, i32, i32, i32, bool)| previous.4 != visible);
                SetWindowPos(
                    surface.0,
                    if has_controls { Some(controls) } else { None },
                    origin.x,
                    origin.y,
                    width.max(1),
                    height.max(1),
                    SWP_NOACTIVATE
                        | SWP_NOOWNERZORDER
                        | if has_controls {
                            SET_WINDOW_POS_FLAGS(0)
                        } else {
                            SWP_NOZORDER
                        },
                )
                .map_err(native)?;
                if visibility_changed {
                    let _ =
                        ShowWindow(surface.0, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                    if visible && has_controls {
                        SetWindowPos(
                            surface.0,
                            Some(controls),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                        )
                        .map_err(native)?;
                    }
                }
                if !has_controls {
                    lower_above_owner(surface.0, parent);
                }
                player.place(width, height);
                applied = Some(placement);
                applied_controls = current_controls;
            } else if repaint && has_video {
                // A resize already updates the stream above. Do not first redraw
                // the old dimensions when WM_PAINT accompanies new geometry.
                player.place(width, height);
            }
            if checked_video && command.paused != paused && value != MEDIA_ENDED {
                if command.paused {
                    player.engine.Pause().map_err(native)?;
                } else {
                    player.engine.Play().map_err(native)?;
                }
                paused = command.paused;
            }
            if checked_video && !info_sent && info_request.is_none() {
                let (sender, receiver) = std::sync::mpsc::channel();
                let source = path.to_path_buf();
                if std::thread::Builder::new()
                    .name("media-info".into())
                    .spawn(move || {
                        let _ = sender.send(info::read(&source));
                    })
                    .is_ok()
                {
                    info_request = Some(receiver);
                } else {
                    info_sent = true;
                }
            }
            if let Some(Ok(read)) = info_request.as_ref().map(|receiver| receiver.try_recv()) {
                info_request = None;
                info_sent = true;
                output.write_all(&report_frame(
                    super::viewer_media::encode_media_info(&read),
                    applied_seek,
                ))?;
                output.flush()?;
            }
            if heartbeat.elapsed() >= Duration::from_millis(100) {
                let (position, duration) = player.progress();
                let (mut width, mut height) = (0, 0);
                let _ = player
                    .engine
                    .GetNativeVideoSize(Some(&mut width), Some(&mut height));
                output.write_all(&report_frame(
                    encode_media_report(value, position, duration, [width, height]),
                    applied_seek,
                ))?;
                output.flush()?;
                heartbeat = Instant::now();
            }
            std::thread::park_timeout(Duration::from_millis(10));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_viewer_media/tests/protocol.rs"]
mod tests;

#[cfg(test)]
#[path = "windows_viewer_media/tests/native.rs"]
mod native_tests;

#[cfg(test)]
#[path = "windows_viewer_media/tests/pointer.rs"]
mod pointer_tests;
