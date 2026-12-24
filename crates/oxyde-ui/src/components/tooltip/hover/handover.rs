//! Publish new metadata with dimmed previous pixels while a preview loads.
use super::{scope::Scope, Sessions};
use crate::components::tooltip::{PreviewPixels, Tooltip};
use gpui::{AnyView, App, Window};
use std::time::{Duration, Instant};

const CHANGE_DELAY: Duration = Duration::from_millis(150);

fn can_publish(elapsed: Duration, preview_ready: bool, cached: bool) -> bool {
    preview_ready && (cached || elapsed >= CHANGE_DELAY)
}

fn ready(view: &AnyView, cx: &mut App) -> bool {
    match view.clone().downcast::<Tooltip>() {
        Ok(tooltip) => tooltip.update(cx, |tooltip, cx| tooltip.ready_for_handover(cx)),
        Err(_) => true,
    }
}

/// What the preview of `view` shows now, if it has one.
pub(super) fn pixels(view: AnyView, cx: &mut App) -> Option<PreviewPixels> {
    let tooltip = view.downcast::<Tooltip>().ok()?;
    let preview = tooltip.read(cx).preview_view.clone()?;
    preview.update(cx, |preview, cx| preview.snapshot_image(cx))
}

pub(super) fn replace(
    scope: Scope,
    key: String,
    revision: u64,
    view: AnyView,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    // An already resolved GPUI asset can be displayed without another frame.
    if ready(&view, cx) {
        super::publish_tooltip(view, window, cx);
        return;
    }
    let started = Instant::now();
    let (shown, ghost) = cx
        .default_global::<Sessions>()
        .windows
        .get(&id)
        .map(|session| (session.tooltip.clone(), session.ghost.clone()))
        .unwrap_or_default();
    // Cards leave a gap between them, which hid the bubble and left its pixels alone.
    let previous = shown.and_then(|view| pixels(view, cx)).or(ghost);
    // Reuse the previous pixels immediately; opacity is applied only at paint.
    if let Some(previous) = previous {
        let preview = view
            .clone()
            .downcast::<Tooltip>()
            .ok()
            .and_then(|tooltip| tooltip.read(cx).preview_view.clone());
        if let Some(preview) = preview {
            // A RAM cache hit still needs asynchronous source validation before
            // GPUI resolves its asset. Keep the old bubble intact until then.
            if !preview.read(cx).may_have_cached_pixels() {
                preview.update(cx, |preview, cx| {
                    preview.transition_image = Some(previous);
                    cx.notify();
                });
                super::publish_tooltip(view.clone(), window, cx);
            }
        }
    }
    let task = window.spawn(cx, async move |cx| loop {
        cx.background_executor()
            .timer(Duration::from_millis(16))
            .await;
        let done = cx
            .update(|window, cx| {
                let current = cx
                    .default_global::<Sessions>()
                    .windows
                    .get(&id)
                    .is_some_and(|session| {
                        session.timing.revision == revision
                            && session.timing.hovered.as_deref() == Some(&key)
                    });
                if !current {
                    return true;
                }
                if !scope.valid(window, cx) {
                    super::clear(window, cx);
                    return true;
                }
                let preview_ready = ready(&view, cx);
                let cached = view
                    .clone()
                    .downcast::<Tooltip>()
                    .ok()
                    .is_some_and(|tooltip| {
                        tooltip.update(cx, |tooltip, cx| tooltip.cached_for_handover(cx))
                    });
                if !can_publish(started.elapsed(), preview_ready, cached) {
                    return false;
                }
                if let Ok(tooltip) = view.clone().downcast::<Tooltip>() {
                    if let Some(preview) = tooltip.read(cx).preview_view.clone() {
                        preview.update(cx, |preview, cx| {
                            preview.transition_image = None;
                            cx.notify();
                        });
                    }
                }
                super::publish_tooltip(view.clone(), window, cx);
                true
            })
            .unwrap_or(true);
        if done {
            break;
        }
    });
    cx.default_global::<Sessions>()
        .windows
        .get_mut(&id)
        .unwrap()
        .task = Some(task);
}

#[cfg(test)]
#[path = "../tests/handover_tests.rs"]
mod tests;
