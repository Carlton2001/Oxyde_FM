use super::super::viewer_media::{ViewerMediaCommand, MEDIA_ENDED, MEDIA_PAUSED, MEDIA_PLAYING};
use super::*;
use std::path::PathBuf;
use std::sync::Arc;

/// The application binary, which serves as its own worker.
fn oxyde() -> PathBuf {
    let executable = crate::platform::built_binary::path("oxyde");
    assert!(
        executable.is_file(),
        "Build oxyde before worker tests: cargo build --offline --workspace --bins"
    );
    executable
}

/// A clip encoded by GStreamer itself, or None where its encoders are missing.
fn encode(directory: &Path, name: &str, pipeline: &str) -> Option<PathBuf> {
    let path = directory.join(name);
    let launched = std::process::Command::new("gst-launch-1.0")
        .arg("-q")
        .args(
            pipeline
                .replace("{out}", &path.display().to_string())
                .split(' '),
        )
        .status();
    if !launched.is_ok_and(|status| status.success()) {
        eprintln!("skipped: gst-launch-1.0 cannot encode {name}");
        return None;
    }
    Some(path)
}

/// Two seconds of silent 16:9 video at 10 fps, without a sound track.
fn clip(directory: &Path) -> Option<PathBuf> {
    encode(
        directory,
        "clip.mp4",
        "videotestsrc num-buffers=20 ! video/x-raw,width=1280,height=720,framerate=10/1 \
        ! videoconvert ! openh264enc ! h264parse ! mp4mux ! filesink location={out}",
    )
}

/// Plays `path` on its own thread, as the Viewer's media queue does.
fn play(
    path: PathBuf,
    command: ViewerMediaCommand,
) -> (
    Arc<ViewerMediaControl>,
    std::thread::JoinHandle<io::Result<()>>,
) {
    play_on(path, false, command)
}

/// As `play`, for a video of a camera or not.
fn play_on(
    path: PathBuf,
    camera: bool,
    command: ViewerMediaCommand,
) -> (
    Arc<ViewerMediaControl>,
    std::thread::JoinHandle<io::Result<()>>,
) {
    let control = Arc::new(ViewerMediaControl::default());
    *control.command.lock().unwrap() = command;
    let session = control.clone();
    (
        control,
        std::thread::spawn(move || {
            let reading = Mutex::new(None);
            supervise_in(&oxyde(), &path, camera.then_some(&reading), &session)
        }),
    )
}

fn wait_for(control: &ViewerMediaControl, what: &str, done: impl Fn(&ViewerMediaControl) -> bool) {
    let started = Instant::now();
    while !done(control) {
        assert_ne!(
            control.status(),
            MEDIA_FAILED,
            "playback failed, waiting for {what}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_video_of_a_camera_waits_for_its_turn_and_one_left_never_has_it() {
    let reading = Mutex::new(());
    let (left, shown) = (ViewerMediaControl::default(), ViewerMediaControl::default());
    left.cancel();
    assert!(turn(&left, &reading).is_none());
    let first = turn(&shown, &reading).unwrap();
    assert!(!shown.queued.load(Ordering::Acquire));

    // Left while another is read: given up at once, not after that one.
    let next = ViewerMediaControl::default();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| turn(&next, &reading).is_none());
        wait_for(&next, "its turn", |next| {
            next.queued.load(Ordering::Acquire)
        });
        next.cancel();
        assert!(waiting.join().unwrap());
    });
    drop(first);
    assert!(turn(&shown, &reading).is_some());
}

#[test]
fn commands_survive_the_pipe_and_sizes_stay_bounded() {
    let command = Command {
        paused: true,
        seek_id: 7,
        seek_ms: 90_000,
        seek_exact: true,
        width: 800,
        height: 450,
        volume: 35,
    };
    assert_eq!(Command::decode(&command.encode()), command);
    let huge = Command {
        width: u32::MAX,
        height: 5000,
        volume: u8::MAX,
        ..command
    };
    assert_eq!(Command::decode(&huge.encode()).width, MAX_SIDE);
    assert_eq!(Command::decode(&huge.encode()).height, MAX_SIDE);
    assert_eq!(Command::decode(&huge.encode()).volume, 100);
}

#[test]
fn video_plays_at_the_viewer_size_then_pauses_seeks_and_ends() {
    plays_pauses_seeks_and_ends(false);
}

#[test]
fn a_copied_video_of_a_camera_plays_pauses_seeks_and_ends() {
    plays_pauses_seeks_and_ends(true);
}

fn plays_pauses_seeks_and_ends(camera: bool) {
    let directory = tempfile::tempdir().unwrap();
    let Some(path) = clip(directory.path()) else {
        return;
    };
    let (control, session) = play_on(
        path,
        camera,
        ViewerMediaCommand {
            rect: [0, 0, 320, 320],
            ..Default::default()
        },
    );
    wait_for(&control, "a frame", |control| {
        control.frame.lock().unwrap().is_some()
    });
    let frame = control.frame.lock().unwrap().take().unwrap();
    assert_eq!(
        frame.dimensions(),
        (320, 180),
        "Scaled to the Viewer, keeping 16:9"
    );
    wait_for(&control, "playing", |control| {
        control.status() == MEDIA_PLAYING && control.duration_ms() == 2000
    });
    assert_eq!(
        control.video_dimensions.load(Ordering::Acquire),
        1280 << 32 | 720,
        "The source size, not the scaled one"
    );
    let info = control.info().expect("stream description");
    assert_eq!(
        (
            info.video_codec_name(),
            info.frame_rate_milli,
            info.audio_codec
        ),
        (Some("H.264"), 10_000, 0)
    );

    control.command.lock().unwrap().paused = true;
    wait_for(&control, "paused", |control| {
        control.status() == MEDIA_PAUSED
    });
    control.seek(1500);
    wait_for(&control, "the seek", |control| {
        (1400..=1600).contains(&control.position_ms())
    });
    control.command.lock().unwrap().paused = false;
    wait_for(&control, "the end", |control| {
        control.status() == MEDIA_ENDED
    });
    assert_eq!(control.position_ms(), 2000);

    control.cancel();
    session.join().unwrap().unwrap();
}

/// A phone held upright films lying pictures, and says how to turn them. The Viewer is wider
/// than high: once turned, the scaled picture no longer fits it.
#[test]
fn a_video_filmed_upright_is_shown_so_at_each_size() {
    let directory = tempfile::tempdir().unwrap();
    let Some(path) = encode(
        directory.path(),
        "upright.mp4",
        "videotestsrc num-buffers=60 ! video/x-raw,width=1280,height=720,framerate=10/1 \
        ! videoconvert ! openh264enc ! h264parse ! taginject tags=image-orientation=rotate-90 \
        ! mp4mux ! filesink location={out}",
    ) else {
        return;
    };
    let (control, session) = play(
        path,
        ViewerMediaCommand {
            rect: [0, 0, 640, 320],
            ..Default::default()
        },
    );
    let shown = |size| {
        wait_for(&control, "a frame of that size", |control| {
            let frame = control.frame.lock().unwrap().take();
            frame.is_some_and(|frame| frame.dimensions() == size)
        });
    };
    shown((180, 320));
    wait_for(&control, "the size of the video", |control| {
        control.video_dimensions.load(Ordering::Acquire) == 720 << 32 | 1280
    });
    control.command.lock().unwrap().rect = [0, 0, 320, 160];
    shown((90, 160));
    control.cancel();
    session.join().unwrap().unwrap();
}

#[test]
fn a_video_shrunk_while_it_plays_goes_on() {
    shrinks_while_playing("");
}

#[test]
fn an_upright_video_shrunk_while_it_plays_goes_on() {
    shrinks_while_playing("! taginject tags=image-orientation=rotate-90 ");
}

/// The Viewer's size changes as the next picture, scaled to the old one, is on its way.
fn shrinks_while_playing(tags: &str) {
    let directory = tempfile::tempdir().unwrap();
    let Some(path) = encode(
        directory.path(),
        "shrunk.mp4",
        &format!(
            "videotestsrc num-buffers=200 ! video/x-raw,width=1280,height=720,framerate=10/1 \
            ! videoconvert ! openh264enc ! h264parse {tags}! mp4mux ! filesink location={{out}}"
        ),
    ) else {
        return;
    };
    let rect = |step: i32| [0, 0, 16 * step, 9 * step];
    let (control, session) = play(
        path,
        ViewerMediaCommand {
            rect: rect(40),
            ..Default::default()
        },
    );
    for step in (20..=40).rev() {
        control.command.lock().unwrap().rect = rect(step);
        wait_for(&control, "a frame of the new size", |control| {
            let frame = control.frame.lock().unwrap().take();
            frame.is_some_and(|frame| frame.height() <= 9 * step as u32)
        });
    }
    control.cancel();
    session.join().unwrap().unwrap();
}

/// A paused sink makes no new picture by itself: the one of the small size would stay.
#[test]
fn a_paused_video_is_made_again_for_a_larger_viewer() {
    let directory = tempfile::tempdir().unwrap();
    let Some(path) = clip(directory.path()) else {
        return;
    };
    let (control, session) = play(
        path,
        ViewerMediaCommand {
            paused: true,
            rect: [0, 0, 320, 180],
            ..Default::default()
        },
    );
    let shown = |size| {
        wait_for(&control, "a frame of that size", |control| {
            let frame = control.frame.lock().unwrap().take();
            frame.is_some_and(|frame| frame.dimensions() == size)
        });
    };
    shown((320, 180));
    control.seek_exact(1000);
    wait_for(&control, "the frame sought", |control| {
        control.frame.lock().unwrap().take().is_some()
    });
    for (rect, size) in [
        ([0, 0, 960, 540], (960, 540)),
        ([0, 0, 1600, 900], (1280, 720)),
    ] {
        control.command.lock().unwrap().rect = rect;
        shown(size);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(control.status(), MEDIA_PAUSED);
        assert!(control.position_ms().abs_diff(1000) <= 100);
        assert!(control.frame.lock().unwrap().is_none(), "Sent once");
    }
    // Larger than the source, or smaller than the picture shown: nothing to make again.
    for rect in [[0, 0, 1900, 1000], [0, 0, 640, 360]] {
        control.command.lock().unwrap().rect = rect;
        std::thread::sleep(Duration::from_millis(500));
        assert!(control.frame.lock().unwrap().is_none());
    }
    control.cancel();
    session.join().unwrap().unwrap();
}

#[test]
fn a_picture_is_outgrown_up_to_the_size_of_its_source() {
    use super::worker::outgrown;
    let source = [1920, 1080];
    assert!(outgrown(source, [640, 360], [1280, 1000]));
    assert!(!outgrown(source, [640, 360], [640, 1000]));
    assert!(!outgrown(source, [640, 360], [320, 200]));
    assert!(!outgrown(source, [639, 360], [640, 360]), "Rounded");
    assert!(!outgrown(source, source, [3840, 2160]), "Never enlarged");
    assert!(!outgrown([0, 0], [0, 0], [800, 600]), "Sound alone");
}

#[test]
fn the_size_of_a_video_is_the_one_shown() {
    use super::worker::as_shown;
    assert_eq!(as_shown((1920, 1080), (640, 360)), [1920, 1080]);
    assert_eq!(as_shown((1920, 1080), (360, 640)), [1080, 1920]);
    assert_eq!(as_shown((1080, 1920), (360, 640)), [1080, 1920]);
    assert_eq!(as_shown((720, 720), (128, 128)), [720, 720]);
}

/// Steps of a few seconds between distant key frames: the nearest one is often the frame
/// playback came from.
#[test]
fn exact_seeks_land_between_distant_key_frames() {
    seeks_exactly(false);
}

#[test]
fn exact_seeks_in_a_copied_video_land_between_distant_key_frames() {
    seeks_exactly(true);
}

fn seeks_exactly(camera: bool) {
    let directory = tempfile::tempdir().unwrap();
    // Thirty seconds whose only key frame is the first.
    let Some(path) = encode(
        directory.path(),
        "distant.mp4",
        "videotestsrc num-buffers=300 ! video/x-raw,width=320,height=180,framerate=10/1 \
        ! videoconvert ! openh264enc gop-size=1000 scene-change-detection=false ! h264parse \
        ! mp4mux ! filesink location={out}",
    ) else {
        return;
    };
    let (control, session) = play_on(
        path,
        camera,
        ViewerMediaCommand {
            paused: true,
            rect: [0, 0, 320, 320],
            ..Default::default()
        },
    );
    wait_for(&control, "paused", |control| {
        control.status() == MEDIA_PAUSED && control.duration_ms() == 30_000
    });
    // The position `seek` stores at once would hide where the player really lands.
    let settle = || std::thread::sleep(Duration::from_millis(1500));
    control.seek(10_000);
    settle();
    assert!(control.position_ms() < 1000, "The nearest key frame");
    for target in [10_000, 20_000, 10_000] {
        control.seek_exact(target);
        settle();
        assert!(
            control.position_ms().abs_diff(target) <= 100,
            "{} ms instead of {target}",
            control.position_ms()
        );
    }
    // A held key: only the last step counts, and playback goes on from it.
    for step in 1..=10 {
        control.seek_exact(10_000 + step * 1000);
        std::thread::sleep(Duration::from_millis(30));
    }
    settle();
    assert!(control.position_ms().abs_diff(20_000) <= 100);
    control.command.lock().unwrap().paused = false;
    wait_for(&control, "playback from the last step", |control| {
        (20_300..25_000).contains(&control.position_ms())
    });
    // A step past the end stops there; one back plays again.
    control.seek_exact(30_000);
    wait_for(&control, "the end", |control| {
        control.status() == MEDIA_ENDED
    });
    control.seek_exact(20_000);
    wait_for(&control, "playback after the end", |control| {
        control.status() == MEDIA_PLAYING && (20_300..25_000).contains(&control.position_ms())
    });
    control.cancel();
    session.join().unwrap().unwrap();
}

#[test]
fn sound_alone_plays_without_frames() {
    let directory = tempfile::tempdir().unwrap();
    let Some(path) = encode(
        directory.path(),
        "silence.ogg",
        "audiotestsrc wave=silence num-buffers=20 ! vorbisenc ! oggmux ! filesink location={out}",
    ) else {
        return;
    };
    let (control, session) = play(
        path,
        ViewerMediaCommand {
            paused: true,
            // A lowered level is part of the player's description.
            volume: 35,
            ..Default::default()
        },
    );
    wait_for(&control, "paused", |control| {
        control.status() == MEDIA_PAUSED && control.duration_ms() > 0
    });
    control.command.lock().unwrap().volume = 0;
    control.wake();
    assert!(control.frame.lock().unwrap().is_none());
    assert_eq!(control.video_dimensions.load(Ordering::Acquire), 0);
    wait_for(&control, "the stream description", |control| {
        control.info().is_some()
    });
    let info = control.info().unwrap();
    assert_eq!(
        (info.audio_codec_name(), info.video_codec),
        (Some("Vorbis"), 0)
    );
    assert!(info.sample_rate > 0 && info.channels > 0);
    control.cancel();
    session.join().unwrap().unwrap();
}

#[test]
fn a_damaged_file_fails_the_session() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("damaged.mp4");
    std::fs::write(&path, b"\0\0\0\x18ftypmp42\0\0\0\0truncated").unwrap();
    let (control, session) = play(path, ViewerMediaCommand::default());
    assert!(session.join().unwrap().is_err());
    assert_eq!(control.status(), MEDIA_FAILED);
}

/// Its videos under 30 MB, ten of them passed over, the next one shown:
/// `cargo test -p oxyde-platform-linux --lib iphone_passed -- --ignored --nocapture`, with
/// `OXYDE_TEST_OXYDE`.
#[test]
#[ignore = "needs an iPhone plugged in"]
fn the_videos_of_an_iphone_passed_over_do_not_delay_the_next_one() {
    let mounts = super::super::linux_gio::device_mounts();
    let camera = mounts.iter().find(|mount| mount.uri.starts_with("gphoto2"));
    let videos: Vec<PathBuf> = std::fs::read_dir(&camera.expect("no iPhone").path)
        .unwrap()
        .flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap())
        .map(|file| file.unwrap())
        .filter(|file| file.metadata().unwrap().len() < 30_000_000)
        .map(|file| file.path())
        .filter(|file| file.extension().is_some_and(|extension| extension == "MOV"))
        .collect();
    let command = ViewerMediaCommand {
        rect: [0, 0, 640, 480],
        visible: true,
        ..Default::default()
    };
    for round in videos.as_chunks::<11>().0.iter().take(4) {
        let (passed, shown) = round.split_at(10);
        let mut left = Vec::new();
        for video in passed {
            let (control, session) = play(video.clone(), command);
            std::thread::sleep(Duration::from_millis(120));
            control.cancel();
            left.push(session);
        }
        let started = Instant::now();
        let (control, session) = play(shown[0].clone(), command);
        while control.status() != MEDIA_PLAYING && !session.is_finished() {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!(
            "{}: {} in {:?}",
            shown[0].file_name().unwrap().to_string_lossy(),
            if session.is_finished() {
                "failed"
            } else {
                "playing"
            },
            started.elapsed()
        );
        control.cancel();
        for session in left {
            session.join().unwrap().unwrap();
        }
        let _ = session.join().unwrap();
    }
}

/// `OXYDE_CAMERA_VIDEO` is a video on a camera or an iPhone, by the folder of GVfs.
#[test]
#[ignore = "needs a camera"]
fn the_first_picture_of_a_video_of_a_camera() {
    let path = PathBuf::from(std::env::var_os("OXYDE_CAMERA_VIDEO").unwrap());
    for camera in [true, false] {
        let started = Instant::now();
        let (control, session) = play_on(path.clone(), camera, ViewerMediaCommand::default());
        while control.frame.lock().unwrap().is_none() {
            assert!(!session.is_finished() && started.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
        eprintln!("copied: {camera}, {:?}", started.elapsed());
        control.cancel();
        session.join().unwrap().unwrap();
    }
}
