//! Compiled only inside a disposable export, as ui::app::probe.
use super::{main_windows::lifecycle, OxydeApp};
use gpui::{point, px, App, Entity, Modifiers, Window};
use std::sync::OnceLock;
use std::time::Instant;

pub(crate) static START: OnceLock<Instant> = OnceLock::new();
pub(super) static PREVIEW: OnceLock<()> = OnceLock::new();
static RESULT: OnceLock<serde_json::Value> = OnceLock::new();

#[derive(Default)]
pub(super) struct Run {
    ready: Option<Instant>,
    requested: Option<Instant>,
    preview: Option<Instant>,
    scroll: Vec<f64>,
    draw: Vec<f64>,
    first_row: usize,
}

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

impl Run {
    pub(super) fn schedule(mut self, app: Entity<OxydeApp>, window: &Window) {
        window.on_next_frame(move |window, cx: &mut App| {
            let finished = app.update(cx, |this, cx| {
                if let Some(start) = self.preview {
                    if PREVIEW.get().is_none() {
                        return false;
                    }
                    RESULT.set(serde_json::json!({
                        "ready_ms": self.ready.unwrap().duration_since(*START.get().unwrap()).as_secs_f64() * 1000.0,
                        "scroll_ms": self.scroll,
                        "draw_ms": self.draw,
                        "preview_ms": elapsed(start),
                        "width": this.list_width,
                        "height": this.list_height,
                    })).unwrap();
                    return true;
                }
                let pane = this.state.find_pane(&this.state.active_pane_id).unwrap();
                let tab = pane.active_tab();
                if tab.filtered_files().len() != 10_000 || !this.list_bounds.contains_key(&pane.id) {
                    return false;
                }
                let scroll = tab.list_scroll.0.borrow().base_handle.clone();
                if scroll.max_offset().y.as_f32() < 24.0 * 200.0 {
                    return false;
                }
                let offset = scroll.offset().y.as_f32();
                let Some((first_row, draw_ms)) = window.migration_draw.take() else {
                    return false;
                };
                if let Some(requested) = self.requested {
                    if first_row <= self.first_row {
                        return false;
                    }
                    self.scroll.push(elapsed(requested));
                    self.draw.push(draw_ms);
                } else {
                    self.ready = Some(Instant::now());
                    assert_eq!(tab.filtered_files()[0].name, "00000.txt");
                }
                if self.scroll.len() == 24 {
                    self.preview = Some(Instant::now());
                    this.move_file_selection("home", Modifiers::default(), cx);
                    this.open_viewer(cx);
                } else {
                    self.requested = Some(Instant::now());
                    self.first_row = first_row;
                    scroll.set_offset(point(px(0.), px(offset - 200.)));
                    cx.notify();
                }
                false
            });
            if finished {
                // GPUI still presents and schedules frames after this callback.
                // Let it finish before closing the window, outside all timings.
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(200))
                        .await;
                    let _ = handle.update(cx, |_, window, cx| {
                        lifecycle::close(&app, "migration probe", window, cx);
                    });
                })
                .detach();
            } else {
                self.schedule(app, window);
            }
        });
    }
}

#[cfg(windows)]
fn peak() -> usize {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let len = std::mem::size_of_val(&info) as u32;
    // SAFETY: the pseudo-handle is borrowed, the buffer has exactly len bytes.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut info, len) }.unwrap();
    info.PeakWorkingSetSize
}

#[cfg(target_os = "linux")]
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let hwm = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .unwrap();
    hwm.split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap()
        * 1024
}

pub(crate) fn finish() {
    let mut result = RESULT.get().expect("window closed before preview").clone();
    result["peak_bytes"] = peak().into();
    std::fs::write("result.json", result.to_string()).unwrap();
}
