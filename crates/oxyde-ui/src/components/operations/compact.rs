use crate::app::OxydeApp;
use crate::elements::focus_ring::{self, keyboard_focused};
use crate::elements::progress_bar::checked_progress_bar;
use crate::i18n::{I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_fs::systems::file_ops::OpStatus;

/// Corners of a card.
const RADIUS: Rems = rems(0.5);

/// The share of an operation done: by bytes, else by files; past 1 while it finalizes.
pub(super) fn completed_share(op: &oxyde_fs::systems::file_ops::OperationProgress) -> f64 {
    if op.total_bytes > 0 {
        op.processed_bytes as f64 / op.total_bytes as f64
    } else if op.total_files > 0 {
        op.processed_files as f64 / op.total_files as f64
    } else {
        0.0
    }
}

/// One nonblocking notification per active operation, in the window it started in
/// (`OxydeApp::shows_progress_of`), sharing the completion stack.
pub(crate) fn render_operation_progress(
    app: &OxydeApp,
    window: &Window,
    cx: &Context<OxydeApp>,
) -> Vec<AnyElement> {
    let theme = *cx.theme();
    app.file_ops
        .list_active_progress()
        .into_iter()
        .filter(|op| app.shows_progress_of(&op.id))
        .map(|op| {
            let owner = cx.entity();
            let operation = op.id.clone();
            let (label, icon) = super::detail::kind(&op.op_type);
            let ratio = completed_share(&op);
            let finalizing = matches!(op.status, OpStatus::Running) && ratio >= 1.0;
            let paused = matches!(op.status, OpStatus::Paused);
            let waiting = super::waits_for_answer(&op.status, op.asking);
            let keyboard = waiting && app.on_question(&op.id, window);
            let ratio = ratio.clamp(0.0, 1.0) as f32;
            // A pause changes lightness, not only hue: the bar, the icon and the label dim.
            let color = if paused {
                theme.text_muted
            } else {
                theme.accent
            };
            let icon = if paused {
                "icons/pause.svg"
            } else if waiting {
                "icons/circle-question-mark.svg"
            } else {
                icon
            };
            let verified = super::verification::verified_fill(&op.verification, paused, theme);
            let progress_label = if paused {
                cx.i18n().text(Message::OpsPaused)
            } else if waiting {
                cx.i18n().text(Message::OpsWaiting)
            } else if finalizing {
                super::verification::short_stage(&op.verification, cx.i18n())
            } else if op.preparing {
                cx.i18n().text(Message::OpsCalculating)
            } else {
                format!("{}%", (ratio * 100.0).round() as u32).into()
            };
            div()
                .id(SharedString::from(format!("operation-progress-{}", op.id)))
                .flex_none()
                // Waiting for an answer, it brings the question back.
                .on_click(move |_, _, cx| {
                    if waiting {
                        crate::app::failed_items::show_question(&owner, &operation, cx);
                    } else {
                        super::open_operations_window(owner.clone(), Some(operation.clone()), cx);
                    }
                })
                .when(keyboard, |card| {
                    let ring = keyboard_focused(&app.regions.question, window);
                    card.relative()
                        .track_focus(&app.regions.question)
                        .when(ring, |card| {
                            card.child(focus_ring::ring(theme).rounded(focus_ring::around(RADIUS)))
                        })
                })
                .w(rems(24.0))
                .min_h(rems(3.0))
                .max_w_full()
                .px(rems(1.0))
                .py(rems(0.75))
                .rounded(RADIUS)
                .border(rems(0.0625))
                .border_color(theme.border)
                .bg(theme.surface)
                .shadow(crate::style::rem_shadow(false))
                .occlude()
                .flex()
                .items_center()
                .gap(rems(0.75))
                .text_size(rems(0.8125))
                .text_color(theme.text)
                .child(
                    svg()
                        .path(icon)
                        .size(rems(1.125))
                        .flex_none()
                        .text_color(color),
                )
                .child(div().flex_none().child(cx.i18n().text(label)))
                .child(div().flex_1().min_w_0().child(checked_progress_bar(
                    format!("operation-progress-bar-{}", op.id),
                    ratio,
                    color,
                    verified,
                    finalizing,
                    cx,
                )))
                .child(
                    div()
                        .min_w(rems(2.5))
                        .flex_none()
                        .text_right()
                        .tabular_figures()
                        .when(paused, |label| label.text_color(theme.text_muted))
                        .child(progress_label),
                )
                .into_any_element()
        })
        .collect()
}
