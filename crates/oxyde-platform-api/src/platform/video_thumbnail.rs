//! Grid video thumbnails: the frame shown at two seconds, or the first frame of a
//! shorter video. Frames come from the hover decoder, which loops shorter streams.
use crate::models::CommandError;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Moment of the video the grid shows.
pub const AT: Duration = Duration::from_secs(2);
/// Bounds decoding when timestamps never reach `AT`.
const MAX_FRAMES: usize = 600;

/// Keeps the first frame and stops at the frame shown at `AT`, or when the stream
/// loops back before reaching it.
#[derive(Default)]
pub struct Picker<I> {
    first: Option<I>,
    previous: Option<I>,
    last_pts: Option<Duration>,
    frames: usize,
    chosen: Option<I>,
}

impl<I: Clone> Picker<I> {
    /// Returns whether more frames are needed.
    pub fn offer(&mut self, image: I, pts: Duration) -> bool {
        if self.chosen.is_some() {
            return false;
        }
        if self.last_pts.is_some_and(|last| pts < last) {
            // Looped: the video is shorter than `AT`.
            self.chosen = self.first.take();
            return false;
        }
        self.frames += 1;
        if pts > AT {
            // The previous frame is still on screen at `AT`.
            self.chosen = Some(self.previous.take().unwrap_or(image));
            return false;
        }
        if pts == AT || self.frames >= MAX_FRAMES {
            self.chosen = Some(image);
            return false;
        }
        if self.first.is_none() {
            self.first = Some(image.clone());
        }
        self.previous = Some(image);
        self.last_pts = Some(pts);
        true
    }

    /// The chosen frame; a stream that stops early gives its first one.
    pub fn finish(self) -> Option<I> {
        self.chosen.or(self.first)
    }
}

pub fn grid_frame<I: Clone + Default + Send + 'static>(
    path: String,
    frames: impl FnOnce(String, Box<dyn FnMut(I, Duration) -> bool + Send>) -> Result<(), CommandError>,
) -> Result<I, CommandError> {
    let picker = Arc::new(Mutex::new(Picker::default()));
    let sink = picker.clone();
    let result = frames(
        path,
        Box::new(move |image, pts| {
            sink.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .offer(image, pts)
        }),
    );
    let picker = std::mem::take(
        &mut *picker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    match (picker.finish(), result) {
        (Some(image), _) => Ok(image),
        (None, Err(error)) => Err(error),
        (None, Ok(())) => Err(CommandError::Other("Video produced no frame".into())),
    }
}
