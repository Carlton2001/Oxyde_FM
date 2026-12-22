use super::controls::{button, button_with_label, choose, edit, restore_focus};
use crate::ui::app::{OxydeApp, PendingFileOperation};
use crate::ui::components::modal::Modal;
use crate::ui::format::format_number;
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::ConflictAction;

pub(super) fn render_frame(
    pending: &PendingFileOperation,
    body: Div,
    simple_width: Option<Pixels>,
    buttons: &super::ConflictButtons,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &App,
) -> impl IntoElement {
    let advanced = pending.dialog.advanced;
    let title = if advanced {
        cx.i18n().text(Message::ConflictAdvancedTitle).to_string()
    } else {
        let mut args = FluentArgs::new();
        args.set(
            "current",
            format_number((pending.dialog.selected + 1) as u64, cx.i18n().language()),
        );
        args.set(
            "total",
            format_number(pending.conflicts.len() as u64, cx.i18n().language()),
        );
        cx.i18n()
            .text_with_args(Message::ConflictStepTitle, &args)
            .to_string()
    };
    let cancel = handle.clone();
    window.set_window_title(&title);
    let header = crate::ui::components::tool_window::header(
        "icons/copy-x.svg",
        title.clone().into(),
        window,
        advanced,
        cx,
        move |window, cx| {
            cancel.update(cx, |app, cx| app.cancel_pending_file_operation(cx));
            restore_focus(&cancel, window, cx);
        },
    );
    let mut modal = Modal::new("conflict-dialog", title, body)
        .fill_window(advanced)
        .content_width(simple_width)
        .header(header)
        .body_padding(
            rems(if advanced { 0.0 } else { 1.25 }),
            rems(if advanced { 0.0 } else { 1.25 }),
        );
    if advanced {
        let (replace, skip) = pending.dialog.counts(&pending.conflicts);
        // Every conflict with a decision is counted once, as a replacement or a skip.
        let all_resolved = replace + skip == pending.conflicts.len();
        let mut args = FluentArgs::new();
        args.set("replace_count", replace);
        args.set("skip_count", skip);
        args.set(
            "replace_number",
            format_number(replace as u64, cx.i18n().language()),
        );
        args.set(
            "skip_number",
            format_number(skip as u64, cx.i18n().language()),
        );
        let apply_label = cx
            .i18n()
            .text_with_args(Message::ConflictApplySummary, &args);
        modal = modal
            .arrow_stops([buttons.back.clone(), buttons.apply.clone()])
            .action(button(
                "conflict-back",
                Message::ConflictBack,
                false,
                &buttons.back,
                handle.clone(),
                |h, cx| edit(h, cx, |p| p.dialog.advanced = false),
                cx,
            ))
            .action(div().flex_1())
            .action(
                button_with_label(
                    "conflict-apply",
                    Message::ConflictApply,
                    Some(apply_label),
                    all_resolved,
                    &buttons.apply,
                    handle.clone(),
                    move |h, cx| {
                        if all_resolved {
                            h.update(cx, |a, cx| a.apply_conflict_decisions(cx));
                        }
                    },
                    cx,
                )
                .when(!all_resolved, |d| d.opacity(0.5)),
            );
    } else {
        modal = modal
            .arrow_stops([
                buttons.cancel.clone(),
                buttons.advanced.clone(),
                buttons.skip_all.clone(),
                buttons.replace_all.clone(),
            ])
            .action(button(
                "conflict-cancel",
                Message::Cancel,
                false,
                &buttons.cancel,
                handle.clone(),
                |h, cx| h.update(cx, |a, cx| a.cancel_pending_file_operation(cx)),
                cx,
            ))
            .action(div().flex_1())
            .action(button(
                "conflict-advanced",
                Message::ConflictAdvanced,
                false,
                &buttons.advanced,
                handle.clone(),
                |h, cx| edit(h, cx, |p| p.dialog.advanced = true),
                cx,
            ))
            .action(div().flex_1())
            .action(button(
                "conflict-skip-all",
                Message::ConflictSkipAll,
                false,
                &buttons.skip_all,
                handle.clone(),
                |h, cx| choose(h, ConflictAction::Skip, true, cx),
                cx,
            ))
            .action(button(
                "conflict-replace-all",
                Message::ConflictReplaceAll,
                true,
                &buttons.replace_all,
                handle.clone(),
                |h, cx| choose(h, ConflictAction::Replace, true, cx),
                cx,
            ));
    }
    let resize_handle = handle.clone();
    let release_handle = handle.clone();
    let resize_events = canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moved = resize_handle.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some((start, initial_width)) = moved
                    .read(cx)
                    .pending_file_operations
                    .front()
                    .and_then(|p| p.dialog.sidebar_resize)
                else {
                    return;
                };
                let delta = event.position - start;
                let dx = delta.x / window.rem_size();
                edit(&moved, cx, |p| {
                    if !event.dragging() {
                        p.dialog.sidebar_resize = None;
                        return;
                    }
                    p.dialog.sidebar_width = (initial_width + dx).clamp(
                        super::MIN_SIDEBAR_WIDTH,
                        super::max_sidebar_width(p.dialog.width),
                    );
                });
            });
            let released = release_handle.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && released
                        .read(cx)
                        .pending_file_operations
                        .front()
                        .is_some_and(|p| p.dialog.sidebar_resize.is_some())
                {
                    edit(&released, cx, |p| p.dialog.sidebar_resize = None);
                }
            });
        },
    )
    .absolute()
    .size_full();
    div()
        .absolute()
        .inset_0()
        .track_focus(pending.dialog.focus.as_ref().unwrap())
        // Tab walks the buttons, which are the window's tab stops, in reading order.
        .tab_group()
        .tab_stop(false)
        .on_key_down(move |event, window, cx| {
            cx.stop_propagation();
            if event.keystroke.key == "tab" {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                return;
            }
            if event.keystroke.key == "escape" {
                handle.update(cx, |a, cx| a.cancel_pending_file_operation(cx));
                restore_focus(&handle, window, cx);
            }
            let modifiers = event.keystroke.modifiers;
            if !(modifiers.control || modifiers.alt || modifiers.shift || modifiers.platform) {
                let key = event.keystroke.key.clone();
                handle.update(cx, |app, cx| {
                    // The search field keeps its own arrows.
                    let typing = app
                        .pending_file_operations
                        .front()
                        .and_then(|p| p.dialog.input.as_ref())
                        .is_some_and(|input| input.read(cx).focus_handle.is_focused(window));
                    let filters = app
                        .pending_file_operations
                        .front()
                        .and_then(|p| p.dialog.filters_focus.as_ref())
                        .is_some_and(|focus| focus.is_focused(window));
                    if !typing
                        && app
                            .pending_file_operations
                            .front_mut()
                            .is_some_and(|p| super::controls::list_key(p, &key, filters))
                    {
                        cx.notify();
                    }
                });
            }
        })
        .on_action(|_: &crate::ui::app::Ouvrir, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Copier, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::CopierNom, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::CopierChemin, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Couper, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Coller, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Renommer, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Supprimer, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::ToutSelectionner, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Annuler, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Refaire, _, cx| cx.stop_propagation())
        .on_action(|_: &crate::ui::app::Actualiser, _, cx| cx.stop_propagation())
        .child(resize_events)
        .child(modal)
}
