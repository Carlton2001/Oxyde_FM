use super::{graph, status_color};
use crate::elements::progress_bar::checked_progress_bar;
use crate::format::{format_number, format_size};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_fs::systems::file_ops::{OpStatus, OperationDetail};

pub(super) fn render(operation: &OperationDetail, cx: &App) -> Div {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let language = i18n.language();
    let final_state = super::super::is_final(&operation.status);
    let color = status_color(&operation.status, theme);
    let ratio = if operation.total_bytes > 0 {
        Some(operation.processed_bytes as f64 / operation.total_bytes as f64)
    } else if operation.total_files > 0 {
        Some(operation.processed_files as f64 / operation.total_files as f64)
    } else {
        match operation.status {
            OpStatus::Completed => Some(1.0),
            OpStatus::Cancelled => Some(0.0),
            _ => None,
        }
    };
    let percentage = ratio.map(|ratio| (ratio * 100.0).clamp(0.0, 100.0).round() as u32);
    let mut items = FluentArgs::new();
    items.set(
        "done",
        format_number(operation.processed_files as u64, language),
    );
    items.set(
        "total",
        format_number(operation.total_files as u64, language),
    );
    items.set("count", operation.total_files as i64);
    let items = match operation.found {
        None => i18n.text_with_args(Message::OpsItems, &items),
        // Nothing to compare with yet: a total of zero would look like nothing to do.
        Some(0) => i18n.text(Message::OpsCalculating),
        Some(found) => {
            let mut args = FluentArgs::new();
            args.set("count", found as i64);
            args.set("number", format_number(found as u64, language));
            i18n.text_with_args(Message::OpsFound, &args)
        }
    };
    // Volume and item count share one line, divided as the status bar divides.
    let volume = if operation.total_bytes > 0 {
        format!(
            "{} / {} • {items}",
            format_size(operation.processed_bytes, false, true, language),
            format_size(operation.total_bytes, false, true, language)
        )
    } else {
        items.to_string()
    };
    let paused = matches!(operation.status, OpStatus::Paused);
    let finalizing =
        matches!(operation.status, OpStatus::Running) && ratio.is_some_and(|ratio| ratio >= 1.0);
    // A failed or stopped copy kept only what it verified: its share is not shown.
    let verifying = matches!(
        operation.status,
        OpStatus::Running | OpStatus::Paused | OpStatus::Completed
    );
    let verified = verifying
        .then(|| {
            super::super::verification::verified_text(
                &operation.verification,
                matches!(operation.status, OpStatus::Completed),
                i18n,
            )
        })
        .flatten();
    let verified_color = if paused {
        theme.text_muted
    } else {
        theme.success_text
    };
    let checked = (!final_state)
        .then(|| super::super::verification::verified_fill(&operation.verification, paused, theme))
        .flatten();
    let displayed_speed = if final_state {
        operation.duration_ms.and_then(|duration| {
            (duration > 0 && operation.processed_bytes > 0)
                .then(|| operation.processed_bytes.saturating_mul(1_000) / duration)
        })
    } else {
        // A paused worker keeps its last speed: the pause is shown instead.
        (!paused && operation.bytes_per_second > 0).then_some(operation.bytes_per_second)
    };
    let speed = displayed_speed
        .map(|speed| {
            let value = format!("{}/s", format_size(speed, false, true, language));
            if final_state {
                let mut args = FluentArgs::new();
                args.set("speed", value);
                i18n.text_with_args(Message::OpsAverage, &args).to_string()
            } else {
                value
            }
        })
        .unwrap_or_else(|| {
            if final_state {
                String::new()
            } else if paused {
                i18n.text(Message::OpsPaused).to_string()
            } else if finalizing {
                super::super::verification::stage(&operation.verification, i18n).to_string()
            } else {
                i18n.text(Message::OpsSpeedWaiting).to_string()
            }
        });
    let temporal = if final_state {
        operation.duration_ms.map(|duration| {
            let mut args = FluentArgs::new();
            args.set("duration", format_elapsed_duration(duration, language));
            i18n.text_with_args(Message::OpsDuration, &args)
        })
    } else if !paused
        && operation.bytes_per_second > 0
        && operation.total_bytes > operation.processed_bytes
    {
        let seconds =
            (operation.total_bytes - operation.processed_bytes) / operation.bytes_per_second;
        let mut args = FluentArgs::new();
        args.set("seconds", format_number(seconds, language));
        Some(i18n.text_with_args(Message::OpsRemaining, &args))
    } else {
        None
    };

    div()
        .flex()
        .flex_col()
        .gap(rems(0.625))
        .tabular_figures()
        .child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap(rems(0.75))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rems(0.125))
                        .child(
                            div()
                                .text_size(rems(1.625))
                                .line_height(relative(1.1))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .child(
                                    percentage
                                        .map(|value| format!("{value}%"))
                                        .unwrap_or_else(|| "-".into()),
                                ),
                        )
                        .child(div().text_color(theme.text_muted).child(volume))
                        .when_some(verified, |column, verified| {
                            column.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(rems(0.375))
                                    .text_color(verified_color)
                                    .child(
                                        svg()
                                            .path("icons/shield-check.svg")
                                            .size(rems(0.875))
                                            .flex_none()
                                            .text_color(verified_color),
                                    )
                                    .child(verified),
                            )
                        }),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(rems(0.25))
                        .child(div().text_color(theme.text).child(speed))
                        .when_some(temporal, |column, temporal| {
                            column.child(
                                div()
                                    .text_size(rems(0.75))
                                    .text_color(theme.text_muted)
                                    .child(temporal),
                            )
                        }),
                ),
        )
        .when(
            !final_state && !operation.speed_history.is_empty(),
            |metrics| {
                metrics.child(graph::render(
                    &operation.id,
                    operation.speed_history.clone(),
                    operation.speed_samples,
                    color,
                    theme.text_muted,
                ))
            },
        )
        .when_some(percentage, |metrics, percentage| {
            metrics.child(checked_progress_bar(
                format!("operation-card-bar-{}", operation.id),
                percentage as f32 / 100.0,
                color,
                checked,
                finalizing,
                cx,
            ))
        })
}

fn format_elapsed_duration(duration_ms: u64, language: crate::i18n::Language) -> String {
    let total_seconds = duration_ms / 1_000;
    if total_seconds < 60 {
        let tenths = duration_ms.saturating_add(50) / 100;
        let decimal = match language {
            crate::i18n::Language::English => '.',
            _ => ',',
        };
        return format!(
            "{}{decimal}{} s",
            format_number(tenths / 10, language),
            tenths % 10
        );
    }
    if total_seconds < 3_600 {
        return format!(
            "{} min {} s",
            format_number(total_seconds / 60, language),
            format_number(total_seconds % 60, language)
        );
    }
    format!(
        "{} h {} min",
        format_number(total_seconds / 3_600, language),
        format_number((total_seconds % 3_600) / 60, language)
    )
}
