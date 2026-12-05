//! Brings the followed folder into view: the tree stays still while the folder is
//! visible, so a row never moves under the pointer, and glides only to reach it.
use gpui::*;
use std::{cell::Cell, time::Instant};

/// Long enough to follow the movement, short enough not to delay the next click.
const DURATION: f32 = 0.25;
/// Rows left between the folder and the edge it comes in by, to show its neighbors.
const MARGIN_ROWS: f32 = 2.0;

#[derive(Clone, Copy)]
struct Run {
    started: Instant,
    from: f32,
    to: f32,
    /// The offset last set, to notice the user scrolling meanwhile.
    last: f32,
}

/// A running vertical glide of a scrolled list, advanced at each render.
#[derive(Default)]
pub(crate) struct Glide(Cell<Option<Run>>);

impl Glide {
    /// Glides the list to bring the row at `top` (from the content's top), `height`
    /// tall, into view; nothing moves when the row is already wholly visible.
    pub(crate) fn reveal(&self, scroll: &ScrollHandle, top: f32, height: f32, content: f32) {
        let viewport = scroll.bounds().size.height.as_f32();
        let current = -scroll.offset().y.as_f32();
        let Some(to) = reveal_target(current, top, height, viewport, content, height) else {
            return;
        };
        if viewport <= 0.0 {
            // Not laid out yet: nothing to glide from.
            self.0.set(None);
            scroll.set_offset(point(scroll.offset().x, px(-to)));
            return;
        }
        self.0.set(Some(Run {
            started: Instant::now(),
            from: current,
            to,
            last: current,
        }));
    }

    /// Moves the list one frame forward. A scroll of the user's stops the glide.
    pub(crate) fn advance(&self, scroll: &ScrollHandle, window: &mut Window) {
        let Some(run) = self.0.get() else {
            return;
        };
        if (-scroll.offset().y.as_f32() - run.last).abs() > 0.5 {
            self.0.set(None);
            return;
        }
        let t = (run.started.elapsed().as_secs_f32() / DURATION).min(1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let y = run.from + (run.to - run.from) * eased;
        scroll.set_offset(point(scroll.offset().x, px(-y)));
        if t < 1.0 {
            self.0.set(Some(Run { last: y, ..run }));
            window.request_animation_frame();
        } else {
            self.0.set(None);
        }
    }
}

/// The scroll position, from the content's top, that shows the row `[top, top + height)`
/// with a margin of rows `row` tall on the side it enters by, or `None` when the row is
/// already wholly within `viewport` at `current`.
pub(crate) fn reveal_target(
    current: f32,
    top: f32,
    height: f32,
    viewport: f32,
    content: f32,
    row: f32,
) -> Option<f32> {
    let bottom = top + height;
    if viewport > 0.0 && top >= current - 0.5 && bottom <= current + viewport + 0.5 {
        return None;
    }
    // A short list keeps what margin fits around the row.
    let margin = (row * MARGIN_ROWS).min(((viewport - height) / 2.0).max(0.0));
    let target = if viewport <= 0.0 || top < current {
        top - margin
    } else {
        bottom + margin - viewport
    };
    let target = target.clamp(0.0, (content - viewport.max(0.0)).max(0.0));
    ((target - current).abs() >= 0.5).then_some(target)
}

#[cfg(test)]
#[path = "tests/glide_tests.rs"]
mod tests;
