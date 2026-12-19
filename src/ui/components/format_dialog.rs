//! Oxyde's Format window for a removable volume (Windows): the drive, what it is for, then
//! the format's fields. The usage at the top fills the fields under it, which stay
//! editable. Formatting runs as an operation once the window closes.
mod layout;
mod lists;

use crate::ui::app::drive_format::{FormatMenu, FormatPrompt, CANCEL, QUICK, SUBMIT, VERIFY};
use crate::ui::app::OxydeApp;
use crate::ui::components::{
    confirmation::{self, Tone},
    dialog,
    modal::{form_row_with_label_width, Modal},
};
use crate::ui::elements::{checkbox::checkbox, focus_ring};
use crate::ui::format::format_size;
use crate::ui::i18n::{FluentArgs, I18n, I18nContext, Message};
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use oxyde_lib::commands::volume_format::{FormatTarget, LabelProblem, PartitionScheme};

/// The labels' column: « Allocation unit size » is the longest.
const LABEL_WIDTH: Rems = rems(8.5);

/// The drive as the window names it: « WIN X (F:) ».
fn drive_name(prompt: &FormatPrompt) -> String {
    let letter = prompt.drive.path.trim_end_matches('\\');
    let label = prompt
        .target
        .as_ref()
        .map_or(prompt.drive.label.as_str(), |target| target.label.as_str());
    if label.is_empty() {
        letter.to_string()
    } else {
        format!("{label} ({letter})")
    }
}

/// The disk's make, bus and size, then the partition holding the volume.
fn description(prompt: &FormatPrompt, i18n: &I18n) -> Vec<String> {
    let language = i18n.language();
    let Some(target) = &prompt.target else {
        return match prompt.read_error {
            Some(_) => vec![i18n.text(Message::FormatReadFailed).to_string()],
            // The disk's and the partition's lines take their place while they are read:
            // the window does not grow when they come.
            None => vec![
                i18n.text(Message::FormatReading).to_string(),
                "\u{a0}".to_string(),
            ],
        };
    };
    let mut disk = Vec::new();
    if let Some(model) = target
        .disk_model
        .as_deref()
        .filter(|model| !model.is_empty())
    {
        disk.push(model.to_string());
    }
    if target.usb {
        disk.push("USB".into());
    }
    if target.disk_bytes > 0 {
        disk.push(format_size(target.disk_bytes, false, true, language));
    }
    let mut lines = Vec::new();
    if !disk.is_empty() {
        lines.push(disk.join(" · "));
    }
    let mut args = FluentArgs::new();
    args.set(
        "system",
        target.file_system.clone().unwrap_or_else(|| "RAW".into()),
    );
    args.set(
        "scheme",
        match target.scheme {
            Some(PartitionScheme::Mbr) => "MBR",
            Some(PartitionScheme::Gpt) => "GPT",
            None => "",
        },
    );
    args.set(
        "size",
        format_size(target.volume_bytes, false, true, language),
    );
    lines.push(
        i18n.text_with_args(Message::FormatVolumeDescription, &args)
            .to_string(),
    );
    lines
}

/// What the window must tell before formatting: a medium refusing writes, a volume
/// leaving most of its disk aside, the disk's other volumes.
fn notes(prompt: &FormatPrompt, i18n: &I18n) -> Vec<SharedString> {
    let Some(target) = &prompt.target else {
        return Vec::new();
    };
    let language = i18n.language();
    let mut notes = Vec::new();
    if target.write_protected {
        notes.push(i18n.text(Message::FormatWriteProtected));
    }
    if target.leaves_disk_unused() {
        let mut args = FluentArgs::new();
        args.set(
            "volume",
            format_size(target.volume_bytes, false, true, language),
        );
        args.set(
            "disk",
            format_size(target.disk_bytes, false, true, language),
        );
        notes.push(i18n.text_with_args(Message::FormatDiskUnused, &args));
    }
    if !target.other_volumes.is_empty() {
        let mut args = FluentArgs::new();
        args.set("volumes", target.other_volumes.join(", "));
        args.set("count", target.other_volumes.len() as i64);
        notes.push(i18n.text_with_args(Message::FormatOtherVolumes, &args));
    }
    notes
}

fn note(text: SharedString, theme: OxydeTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(rems(0.5))
        .text_size(rems(0.75))
        .text_color(theme.text_muted)
        .child(
            svg()
                .path("icons/info.svg")
                .size(rems(0.875))
                .mt(rems(0.0625))
                .flex_none()
                .text_color(theme.text_muted),
        )
        .child(div().flex_1().min_w_0().child(text))
}

/// The disk a reset erases: its model, or its number, and its size.
fn disk_name(target: &FormatTarget, i18n: &I18n) -> String {
    let size = format_size(target.disk_bytes, false, true, i18n.language());
    match (&target.disk_model, target.disk_number) {
        (Some(model), _) if !model.trim().is_empty() => format!("{} ({size})", model.trim()),
        (_, Some(number)) => format!("#{number} ({size})"),
        _ => size,
    }
}

/// Who holds the volume, tinted as an operation notice's cause.
/// A problem with the volume, read in its own box from the dialog's start.
fn alert(text: SharedString, theme: OxydeTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(rems(0.5))
        .mt(rems(0.25))
        .px(rems(0.75))
        .py(rems(0.5))
        .rounded_md()
        .bg(theme.error.opacity(0.08))
        .text_color(theme.error)
        .child(
            svg()
                .path("icons/circle-x.svg")
                .size(rems(0.875))
                .mt(rems(0.125))
                .flex_none()
                .text_color(theme.error),
        )
        .child(div().flex_1().min_w_0().child(text))
}

/// The label's problem, under the field and from its start like the hints.
fn label_error(text: SharedString, theme: OxydeTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(rems(0.375))
        .pl(LABEL_WIDTH + rems(0.75))
        .text_size(rems(0.75))
        .text_color(theme.error)
        .child(
            svg()
                .path("icons/circle-x.svg")
                .size(rems(0.75))
                .mt(rems(0.125))
                .flex_none()
                .text_color(theme.error),
        )
        .child(div().flex_1().min_w_0().child(text))
}

fn hint(text: SharedString, theme: OxydeTheme) -> Div {
    div()
        .pl(LABEL_WIDTH + rems(0.75))
        .text_size(rems(0.75))
        .text_color(theme.text_muted)
        .child(text)
}

fn label_problem(prompt: &FormatPrompt, i18n: &I18n) -> Option<SharedString> {
    let mut args = FluentArgs::new();
    args.set("system", prompt.file_system.name());
    match prompt.label_problem()? {
        LabelProblem::TooLong { limit } => {
            args.set("limit", limit as i64);
            Some(i18n.text_with_args(Message::FormatLabelTooLong, &args))
        }
        LabelProblem::Character(character) => {
            args.set("character", character.to_string());
            Some(i18n.text_with_args(Message::FormatLabelCharacter, &args))
        }
    }
}

/// Flips the option at `control`: Quick format or the capacity check.
fn toggle(prompt: &mut FormatPrompt, control: usize) {
    if control == QUICK {
        prompt.quick = !prompt.quick;
    } else {
        prompt.verify = !prompt.verify;
    }
}

fn check_row(
    id: &'static str,
    control: usize,
    text: SharedString,
    prompt: &FormatPrompt,
    handle: &Entity<OxydeApp>,
    window: &Window,
    theme: OxydeTheme,
) -> Stateful<Div> {
    let focus = prompt.controls[control].clone();
    let checked = if control == QUICK {
        prompt.quick
    } else {
        prompt.verify
    };
    let click = handle.clone();
    div()
        .id(id)
        .track_focus(&focus)
        .flex()
        .items_center()
        .gap(rems(0.5))
        .ml(LABEL_WIDTH + rems(0.75))
        .py_1()
        .on_click(move |_, window, cx| {
            click.update(cx, |view, cx| {
                if let Some(prompt) = &mut view.format_prompt {
                    toggle(prompt, control);
                    window.focus(&prompt.controls[control], cx);
                    cx.notify();
                }
            })
        })
        .child(focus_ring::focus_ring(
            checkbox(theme, checked, false),
            focus_ring::keyboard_focused(&focus, window),
            false,
            theme,
        ))
        .child(text)
}

pub(crate) fn render(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let prompt = view.format_prompt.as_ref().expect("format prompt");
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let name = drive_name(prompt);
    let ready = prompt.request().is_some();

    let details = description(prompt, i18n)
        .into_iter()
        .map(|line| confirmation::detail(line, theme))
        .collect();
    let mut body = div()
        .flex()
        .flex_col()
        .gap(rems(0.5))
        .text_size(rems(0.8125))
        .child(confirmation::body(
            if prompt.drive.is_usb() {
                "icons/usb.svg"
            } else {
                "icons/hard-drive.svg"
            },
            Tone::Neutral,
            name.clone().into(),
            details,
            None,
            theme,
        ));
    if let Some(bar) = layout::bar(prompt, i18n, theme) {
        body = body.child(bar);
    }
    if let Some(error) = &prompt.read_error {
        body = body.child(alert(error.clone().into(), theme));
    }
    for text in notes(prompt, i18n) {
        body = body.child(note(text, theme));
    }

    let row = |message: Message, value: AnyElement| {
        form_row_with_label_width(i18n.text(message), value, LABEL_WIDTH, cx)
    };
    let partitions = lists::trigger(
        prompt,
        FormatMenu::Partitions,
        i18n.text(lists::partitions_label(prompt.partitions)),
        &handle,
        window,
        cx,
    );
    let usage = lists::trigger(
        prompt,
        FormatMenu::Usage,
        i18n.text(lists::usage_label(prompt.usage)),
        &handle,
        window,
        cx,
    );
    let system = lists::trigger(
        prompt,
        FormatMenu::FileSystem,
        prompt.file_system.name().into(),
        &handle,
        window,
        cx,
    );
    let cluster = lists::trigger(
        prompt,
        FormatMenu::Cluster,
        lists::cluster_label(prompt, cx),
        &handle,
        window,
        cx,
    );
    body = body
        .child(crate::ui::elements::separator::horizontal(theme.border))
        .child(row(
            Message::FormatPartitions,
            partitions.into_any_element(),
        ))
        .when(prompt.partitions.is_some(), |body| {
            body.child(hint(i18n.text(Message::FormatPartitionsHint), theme))
        })
        .child(row(Message::FormatUsage, usage.into_any_element()))
        .child(hint(
            i18n.text(lists::usage_hint(prompt.usage, prompt.file_system)),
            theme,
        ))
        .child(row(Message::FormatFileSystem, system.into_any_element()))
        .child(row(Message::FormatCluster, cluster.into_any_element()))
        .child(row(
            Message::FormatLabel,
            prompt.label.clone().into_any_element(),
        ));
    if let Some(problem) = label_problem(prompt, i18n) {
        body = body.child(label_error(problem, theme));
    }
    body = body
        .child(check_row(
            "format-quick",
            QUICK,
            i18n.text(Message::FormatQuick),
            prompt,
            &handle,
            window,
            theme,
        ))
        .when(!prompt.quick, |body| {
            body.child(hint(i18n.text(Message::FormatFullHint), theme))
        })
        .child(check_row(
            "format-verify",
            VERIFY,
            i18n.text(Message::FormatVerify),
            prompt,
            &handle,
            window,
            theme,
        ))
        .when(prompt.verify, |body| {
            body.child(hint(i18n.text(Message::FormatVerifyHint), theme))
        });
    if let Some(users) = prompt.users.as_ref().filter(|users| users.busy()) {
        let text = if users.programs.is_empty() {
            i18n.text(Message::FormatInUseUnknown)
        } else {
            let mut args = FluentArgs::new();
            args.set("applications", users.programs.join(", "));
            i18n.text_with_args(Message::FormatInUse, &args)
        };
        body = body.child(alert(text, theme));
    }
    let warning = match (&prompt.target, prompt.partitions) {
        (Some(target), Some(_)) => {
            let mut args = FluentArgs::new();
            args.set("disk", disk_name(target, i18n));
            i18n.text_with_args(Message::FormatDiskWarning, &args)
        }
        _ => {
            let mut args = FluentArgs::new();
            args.set("drive", name.clone());
            i18n.text_with_args(Message::FormatWarning, &args)
        }
    };
    body = body.child(
        div()
            .mt(rems(0.5))
            .child(confirmation::warning(warning, theme)),
    );
    let outside = handle.clone();
    let body = div()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            outside.update(cx, |view, cx| {
                if let Some(prompt) = &mut view.format_prompt {
                    if prompt.menu.take().is_some() {
                        cx.notify();
                    }
                }
            })
        })
        .child(body);
    let body = lists::open_list(body, prompt, &handle, window, cx);
    let i18n = cx.i18n();

    let mut title = FluentArgs::new();
    title.set("drive", name);
    let (cancel, submit, close) = (handle.clone(), handle.clone(), handle.clone());
    let modal = Modal::new(
        "format-dialog",
        i18n.text_with_args(Message::FormatTitle, &title),
        body,
    )
    .title_icon("icons/paint-roller.svg")
    .on_close(move |_, cx| close.update(cx, |view, cx| view.cancel_format_prompt(cx)))
    .button(
        dialog::button(
            "format-cancel",
            i18n.text(Message::Cancel),
            crate::ui::elements::button::ButtonVariant::Secondary,
        )
        .focus(&prompt.controls[CANCEL])
        .on_press(move |_, cx| cancel.update(cx, |view, cx| view.cancel_format_prompt(cx))),
    )
    .button(
        dialog::button(
            "format-submit",
            i18n.text(if prompt.forces() {
                Message::FormatForceAction
            } else {
                Message::FormatAction
            }),
            Tone::Danger.variant(),
        )
        .focus(&prompt.controls[SUBMIT])
        .enabled(ready && !prompt.checking)
        .on_press(move |_, cx| submit.update(cx, |view, cx| view.submit_format_prompt(cx))),
    );
    let keyboard = handle.clone();
    div()
        .absolute()
        .inset_0()
        .track_focus(&prompt.focus)
        .on_key_down(move |event, window, cx| {
            keyboard.update(cx, |view, cx| key_down(view, event, window, cx));
        })
        .child(modal)
}

fn key_down(
    view: &mut OxydeApp,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) {
    let Some(prompt) = &mut view.format_prompt else {
        return;
    };
    let key = event.keystroke.key.as_str();
    let list = FormatMenu::ALL
        .into_iter()
        .find(|menu| prompt.controls[menu.index()].is_focused(window));
    match key {
        "escape" if prompt.menu.is_some() => {
            prompt.menu = None;
            cx.notify();
        }
        "escape" => view.cancel_format_prompt(cx),
        "tab" => {
            let mut order: Vec<FocusHandle> = prompt.controls[..QUICK].to_vec();
            order.insert(QUICK, prompt.label.read(cx).focus_handle.clone());
            order.extend(prompt.controls[QUICK..].iter().cloned());
            prompt.menu = None;
            dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx);
            cx.notify();
        }
        "enter" | "space" | "down" if list.is_some() => {
            if let Some(menu) = list {
                view.toggle_format_menu(menu, window, cx);
            }
        }
        "space" if prompt.controls[QUICK].is_focused(window) => {
            toggle(prompt, QUICK);
            cx.notify();
        }
        "space" if prompt.controls[VERIFY].is_focused(window) => {
            toggle(prompt, VERIFY);
            cx.notify();
        }
        "enter" if prompt.controls[CANCEL].is_focused(window) => view.cancel_format_prompt(cx),
        "enter" => view.submit_format_prompt(cx),
        _ => return,
    }
    cx.stop_propagation();
}
