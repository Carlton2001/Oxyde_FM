use crate::ui::elements::motion;
use crate::ui::scale::{logical, rem_pixels};
use gpui::prelude::*;
use gpui::*;

#[cfg(test)]
#[path = "tests/grid.rs"]
mod grid_tests;

#[cfg(test)]
#[path = "tests/curve.rs"]
mod curve_tests;

const COLUMNS: usize = 12;
const ROWS: usize = 4;
/// Steps across the plot, one per sample: 30 seconds.
const STEPS: usize = 59;
/// Samples averaged into each point, the latest and those before it: half-second
/// samples swing with every write the device holds back, which the trend should
/// not. Before, never after, so a point keeps its value once drawn.
const WINDOW: usize = 5;
/// Between two samples, the time the graph takes to slide by one step.
const SAMPLE: std::time::Duration = std::time::Duration::from_millis(500);

/// Where samples are drawn: as wide as the progress bar below, inset vertically
/// so the line's peaks stay inside.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plot {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl Plot {
    fn within(bounds: Bounds<Pixels>) -> Self {
        let x = bounds.origin.x.as_f32();
        let y = bounds.origin.y.as_f32();
        Self {
            left: x,
            right: x + bounds.size.width.as_f32(),
            top: y + logical(4.0),
            bottom: y + bounds.size.height.as_f32() - logical(4.0),
        }
    }

    /// Grid lines framing the plot exactly: verticals, then horizontals.
    fn grid(&self) -> (Vec<f32>, Vec<f32>) {
        let step = |from: f32, to: f32, cells: usize| {
            (0..=cells)
                .map(|index| from + (to - from) * index as f32 / cells as f32)
                .collect::<Vec<_>>()
        };
        (
            step(self.left, self.right, COLUMNS),
            step(self.top, self.bottom, ROWS),
        )
    }
}

/// Speed over time on a grid that fades downward, as a trace on paper. It slides
/// left as each sample arrives, and its scale eases to a new maximum. `recorded`
/// counts the samples since the start, `id` names the operation.
pub(super) fn render(
    id: &str,
    samples: Vec<u64>,
    recorded: u64,
    color: Hsla,
    grid_color: Hsla,
) -> impl IntoElement {
    let values = plotted(&samples);
    let peak = values.iter().copied().fold(0.0, f64::max).max(1.0) as f32;
    let arrival = SharedString::from(format!("operation-speed-{id}-{recorded}"));
    div().w_full().h(rems(6.0)).with_spring(
        SharedString::from(format!("operation-speed-scale-{id}")),
        motion::rescale(peak),
        move |graph, scale| {
            graph.child(div().size_full().with_animation(
                arrival,
                Animation::new(SAMPLE),
                move |chart, delta| {
                    chart.child(trace(values.clone(), scale, delta, color, grid_color))
                },
            ))
        },
    )
}

/// The graph `delta` into the arrival of its newest value, against `scale`.
fn trace(
    values: Vec<f64>,
    scale: f32,
    delta: f32,
    color: Hsla,
    grid_color: Hsla,
) -> Canvas<Bounds<Pixels>> {
    canvas(
        |bounds, _, _| bounds,
        move |_, bounds: Bounds<Pixels>, window, _| {
            if bounds.size.width.as_f32() <= logical(18.0)
                || bounds.size.height.as_f32() <= logical(10.0)
            {
                return;
            }
            let plot = Plot::within(bounds);
            let line = px(logical(1.0));
            let (columns, rows) = plot.grid();
            let fade = |at: f32| {
                let depth = (at - plot.top) / (plot.bottom - plot.top);
                grid_color.opacity(0.28 * (1.0 - depth * 0.85))
            };
            for x in columns {
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(x) - line / 2.0, px(plot.top)),
                        size(line, px(plot.bottom - plot.top)),
                    ),
                    linear_gradient(
                        180.0,
                        linear_color_stop(fade(plot.top), 0.0),
                        linear_color_stop(fade(plot.bottom), 1.0),
                    ),
                ));
            }
            for y in rows {
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(plot.left), px(y) - line / 2.0),
                        size(px(plot.right - plot.left), line),
                    ),
                    fade(y),
                ));
            }
            let step = (plot.right - plot.left) / STEPS as f32;
            let height = plot.bottom - plot.top;
            let points: Vec<_> = placed(&values, delta)
                .into_iter()
                .map(|(column, value)| {
                    let share = (value as f32 / scale.max(1.0)).min(1.0);
                    point(
                        px(plot.left + column * step),
                        px(plot.bottom - share * height),
                    )
                })
                .collect();
            let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
                return;
            };
            if points.len() < 2 {
                return;
            }
            // Values sliding in and out past the sides are cut at the plot's edges.
            let mask = ContentMask {
                bounds: Bounds::new(
                    point(px(plot.left), bounds.origin.y),
                    size(px(plot.right - plot.left), bounds.size.height),
                ),
            };
            window.with_content_mask(Some(mask), |window| {
                let mut area = PathBuilder::fill();
                area.move_to(point(first.x, px(plot.bottom)));
                area.line_to(first);
                curve_through(&mut area, &points);
                area.line_to(point(last.x, px(plot.bottom)));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, color.opacity(0.14));
                }
                let mut trace = PathBuilder::stroke(rem_pixels(rems(0.09375)));
                trace.move_to(first);
                curve_through(&mut trace, &points);
                if let Ok(path) = trace.build() {
                    window.paint_path(path, color);
                }
            });
        },
    )
    .size_full()
}

/// The values drawn: each sample averaged with those before it, the last
/// `STEPS + 2`, one of which slides out on the left while the newest comes in.
/// The first sample starts from a copy of itself, so that it draws a line growing
/// from the left as the next ones do; the copy slides out first.
fn plotted(samples: &[u64]) -> Vec<f64> {
    let smoothed: Vec<f64> = samples
        .first()
        .map(|&first| first as f64)
        .into_iter()
        .chain((0..samples.len()).map(|index| {
            let window = &samples[(index + 1).saturating_sub(WINDOW)..=index];
            window.iter().sum::<u64>() as f64 / window.len() as f64
        }))
        .collect();
    smoothed[smoothed.len().saturating_sub(STEPS + 2)..].to_vec()
}

/// Each value's column, in steps from the left, and its height, `delta` into the
/// newest's arrival. Until the plot is full, the newest grows out of the value
/// before it; then all slide one step left and the newest comes in on the right.
fn placed(values: &[f64], delta: f32) -> Vec<(f32, f64)> {
    let count = values.len();
    if count > STEPS + 1 {
        return values
            .iter()
            .enumerate()
            .map(|(index, value)| (index as f32 - delta, *value))
            .collect();
    }
    let mut placed: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(index, value)| (index as f32, *value))
        .collect();
    if count >= 2 {
        let (before, newest) = (values[count - 2], values[count - 1]);
        if delta < 0.01 {
            placed.pop();
        } else {
            placed[count - 1] = (
                (count - 2) as f32 + delta,
                before + (newest - before) * delta as f64,
            );
        }
    }
    placed
}

/// The slope at each point, flat at a peak or a trough, so a curve through them
/// never rises above the highest nor dips below the lowest.
fn slopes(xs: &[f32], ys: &[f32]) -> Vec<f32> {
    let widths: Vec<f32> = xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let secants: Vec<f32> = ys
        .windows(2)
        .zip(&widths)
        .map(|(pair, width)| (pair[1] - pair[0]) / width)
        .collect();
    (0..ys.len())
        .map(|index| match (index.checked_sub(1), secants.get(index)) {
            (Some(previous), Some(&after)) => {
                let before = secants[previous];
                if before * after <= 0.0 {
                    return 0.0;
                }
                let (left, right) = (widths[previous], widths[index]);
                3.0 * (left + right)
                    / ((2.0 * right + left) / before + (right + 2.0 * left) / after)
            }
            (Some(previous), None) => secants[previous],
            (None, Some(&only)) => only,
            (None, None) => 0.0,
        })
        .collect()
}

/// From the first point, a smooth curve through the others.
fn curve_through(path: &mut PathBuilder, points: &[Point<Pixels>]) {
    let xs: Vec<f32> = points.iter().map(|point| point.x.as_f32()).collect();
    let ys: Vec<f32> = points.iter().map(|point| point.y.as_f32()).collect();
    let slopes = slopes(&xs, &ys);
    for index in 1..points.len() {
        let (from, to) = (points[index - 1], points[index]);
        let third = (xs[index] - xs[index - 1]) / 3.0;
        path.cubic_bezier_to(
            to,
            point(from.x + px(third), from.y + px(slopes[index - 1] * third)),
            point(to.x - px(third), to.y - px(slopes[index] * third)),
        );
    }
}
