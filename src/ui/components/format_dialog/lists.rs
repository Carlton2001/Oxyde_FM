//! The Format window's four lists: partitions, usage, file system and allocation unit.
//! Each is a field-like button opening its choices under it, in an owned popup.
use crate::ui::app::drive_format::{FormatMenu, FormatPrompt};
use crate::ui::app::OxydeApp;
use crate::ui::components::{popup, select_menu};
use crate::ui::i18n::{FluentArgs, I18nContext, Language, Message};
use crate::ui::theme::{OxydeTheme, ThemeContext};
use gpui::{prelude::*, *};
use oxyde_platform_api::commands::volume_format::{
    cluster_sizes, default_cluster, FileSystem, PartitionScheme, Usage, FAT32_SYSTEM_LIMIT,
};
use std::rc::Rc;

/// Keeping the disk's partitions, or resetting it to one in a scheme.
pub(super) fn partitions_label(partitions: Option<PartitionScheme>) -> Message {
    match partitions {
        None => Message::FormatPartitionsKeep,
        Some(PartitionScheme::Mbr) => Message::FormatPartitionsMbr,
        Some(PartitionScheme::Gpt) => Message::FormatPartitionsGpt,
    }
}

pub(super) fn usage_label(usage: Usage) -> Message {
    match usage {
        Usage::Universal => Message::FormatUsageUniversal,
        Usage::Devices => Message::FormatUsageDevices,
        Usage::Windows => Message::FormatUsageWindows,
        Usage::Custom => Message::FormatUsageCustom,
    }
}

/// What a usage is for, under it in its list.
fn usage_detail(usage: Usage) -> Option<Message> {
    match usage {
        Usage::Universal => Some(Message::FormatUsageUniversalHint),
        Usage::Devices => Some(Message::FormatUsageDevicesHint),
        Usage::Windows => Some(Message::FormatUsageWindowsHint),
        Usage::Custom => None,
    }
}

/// What a file system gives, under it in its list.
fn file_system_detail(file_system: FileSystem) -> Message {
    match file_system {
        FileSystem::ExFat => Message::FormatExfatHint,
        FileSystem::Fat32 => Message::FormatFat32Hint,
        FileSystem::Ntfs => Message::FormatNtfsHint,
    }
}

/// What a disk reset's partition scheme suits, under it in its list.
fn scheme_detail(scheme: PartitionScheme) -> Message {
    match scheme {
        PartitionScheme::Mbr => Message::FormatPartitionsMbrHint,
        PartitionScheme::Gpt => Message::FormatPartitionsGptHint,
    }
}

/// An allocation unit as Windows lists them: 512 bytes, 4 KB, 1 MB.
pub(super) fn cluster_text(bytes: u32, language: Language) -> String {
    let units = crate::ui::format::size_units(language);
    let (value, unit) = match bytes {
        b if b >= 1 << 20 => (b >> 20, units[2]),
        b if b >= 1 << 10 => (b >> 10, units[1]),
        b => (b, units[0]),
    };
    format!("{value} {unit}")
}

pub(super) fn cluster_label(prompt: &FormatPrompt, cx: &App) -> SharedString {
    let language = cx.i18n().language();
    match prompt.cluster {
        Some(bytes) => cluster_text(bytes, language).into(),
        None => {
            let mut args = FluentArgs::new();
            args.set(
                "size",
                cluster_text(
                    default_cluster(prompt.file_system, prompt.volume_bytes()),
                    language,
                ),
            );
            cx.i18n()
                .text_with_args(Message::FormatClusterDefault, &args)
        }
    }
}

impl OxydeApp {
    /// Opens the list `menu`, or closes it when it is the one open.
    pub(crate) fn toggle_format_menu(
        &mut self,
        menu: FormatMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(prompt) = &mut self.format_prompt {
            if prompt.target.is_none() {
                return;
            }
            prompt.menu = (prompt.menu != Some(menu)).then_some(menu);
            window.focus(&prompt.controls[menu.index()], cx);
            cx.notify();
        }
    }

    fn close_format_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(prompt) = &mut self.format_prompt {
            if prompt.menu.take().is_some() {
                cx.notify();
            }
        }
    }
}

/// The button of `menu`, showing `value`.
pub(super) fn trigger(
    prompt: &FormatPrompt,
    menu: FormatMenu,
    value: SharedString,
    handle: &Entity<OxydeApp>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let theme = *cx.theme();
    let index = menu.index();
    let enabled = prompt.target.is_some();
    let (toggle, measure) = (handle.clone(), handle.clone());
    select_menu::trigger(
        ("format-list", index),
        value,
        prompt.controls[index].is_focused(window) || prompt.menu == Some(menu),
        enabled,
        cx,
    )
    .w_full()
    .track_focus(&prompt.controls[index])
    .focus(move |style| style.border_color(theme.accent))
    .child(
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, cx| {
                let bounds = popup::owner_bounds(window, cx, bounds);
                measure.update(cx, |view, cx| {
                    if let Some(prompt) = &mut view.format_prompt {
                        if prompt.bounds[index] != Some(bounds) {
                            prompt.bounds[index] = Some(bounds);
                            if prompt.menu == Some(menu) {
                                cx.notify();
                            }
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
        cx.stop_propagation();
        toggle.update(cx, |view, cx| view.toggle_format_menu(menu, window, cx));
    })
}

/// The open list, in its own window, or drawn in this one when the system refuses it.
pub(super) fn open_list(
    body: Div,
    prompt: &FormatPrompt,
    handle: &Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> Div {
    let Some(menu) = prompt.menu else {
        return body;
    };
    let bounds = prompt.bounds[menu.index()].unwrap_or_default();
    if popup::supported(window, cx) {
        popup::show(
            "format-list",
            popup::PopupAnchor::element(bounds),
            handle.clone(),
            window,
            cx,
            move |view| {
                view.format_prompt
                    .as_ref()
                    .is_some_and(|prompt| prompt.menu == Some(menu))
            },
            move |view, _, cx| {
                let Some(prompt) = view.format_prompt.as_ref() else {
                    return div().into_any_element();
                };
                choices(prompt, menu, &cx.entity(), *cx.theme(), cx).into_any_element()
            },
            |view, _, cx| view.close_format_menu(cx),
        );
        return body;
    }
    let shut = handle.clone();
    let close: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |_, cx| {
        shut.update(cx, |view, cx| view.close_format_menu(cx));
    });
    let list = choices(prompt, menu, handle, *cx.theme(), cx);
    let shown = crate::ui::components::client_decorations::content_bounds(window);
    body.child(
        deferred(
            anchored()
                .position(select_menu::list_origin(bounds) - shown.origin)
                .snap_to_window_with_margin(crate::ui::scale::rem_pixels(rems(0.5)))
                .child(popup::keyboard::integrated("format-list", close, list)),
        )
        .with_priority(1),
    )
}

/// One choice: its label, an optional note at its right, an optional line under it
/// telling what it is for, and what it does.
struct Choice {
    label: SharedString,
    note: Option<SharedString>,
    detail: Option<SharedString>,
    chosen: bool,
    enabled: bool,
    pick: Rc<dyn Fn(&mut FormatPrompt)>,
}

fn entries(prompt: &FormatPrompt, menu: FormatMenu, cx: &App) -> Vec<Choice> {
    let i18n = cx.i18n();
    let volume = prompt.volume_bytes();
    match menu {
        FormatMenu::Partitions => {
            let disk = prompt
                .target
                .as_ref()
                .map_or((0, 512), |target| (target.disk_bytes, target.sector_bytes));
            let mut items = vec![Choice {
                label: i18n.text(Message::FormatPartitionsKeep),
                note: Some(i18n.text(Message::FormatPartitionsKeepNote)),
                detail: None,
                chosen: prompt.partitions.is_none(),
                enabled: true,
                pick: Rc::new(|prompt| prompt.choose_partitions(None)),
            }];
            items.extend(PartitionScheme::ALL.into_iter().map(|scheme| Choice {
                label: i18n.text(partitions_label(Some(scheme))),
                note: Some(i18n.text(Message::FormatPartitionsResetNote)),
                detail: Some(i18n.text(scheme_detail(scheme))),
                chosen: prompt.partitions == Some(scheme),
                enabled: prompt.can_reset_disk() && scheme.fits(disk.0, disk.1),
                pick: Rc::new(move |prompt| prompt.choose_partitions(Some(scheme))),
            }));
            items
        }
        FormatMenu::Usage => Usage::PRESETS
            .into_iter()
            .map(|usage| {
                let system = usage.file_system().unwrap_or(FileSystem::ExFat);
                Choice {
                    label: i18n.text(usage_label(usage)),
                    note: Some(system.name().into()),
                    detail: usage_detail(usage).map(|message| i18n.text(message)),
                    chosen: prompt.usage == usage,
                    enabled: system.fits(volume),
                    pick: Rc::new(move |prompt| prompt.choose_usage(usage)),
                }
            })
            .collect(),
        FormatMenu::FileSystem => FileSystem::ALL
            .into_iter()
            .map(|system| Choice {
                label: system.name().into(),
                // Windows itself stops at 32 GB: Oxyde writes those volumes.
                note: (system == FileSystem::Fat32 && volume > FAT32_SYSTEM_LIMIT)
                    .then(|| i18n.text(Message::FormatFat32Large)),
                detail: Some(i18n.text(file_system_detail(system))),
                chosen: prompt.file_system == system,
                enabled: system.fits(volume),
                pick: Rc::new(move |prompt| prompt.choose_file_system(system)),
            })
            .collect(),
        FormatMenu::Cluster => {
            let language = i18n.language();
            let mut items = vec![Choice {
                label: {
                    let mut args = FluentArgs::new();
                    args.set(
                        "size",
                        cluster_text(default_cluster(prompt.file_system, volume), language),
                    );
                    i18n.text_with_args(Message::FormatClusterDefault, &args)
                },
                note: None,
                detail: None,
                chosen: prompt.cluster.is_none(),
                enabled: true,
                pick: Rc::new(|prompt| prompt.choose_cluster(None)),
            }];
            items.extend(
                cluster_sizes(prompt.file_system, volume)
                    .into_iter()
                    .map(|bytes| Choice {
                        label: cluster_text(bytes, language).into(),
                        note: None,
                        detail: None,
                        chosen: prompt.cluster == Some(bytes),
                        enabled: true,
                        pick: Rc::new(move |prompt| prompt.choose_cluster(Some(bytes))),
                    }),
            );
            items
        }
    }
}

fn choices(
    prompt: &FormatPrompt,
    menu: FormatMenu,
    handle: &Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &App,
) -> Stateful<Div> {
    let width = prompt.bounds[menu.index()].map_or(px(0.0), |bounds| bounds.size.width);
    let mut list = select_menu::surface(theme)
        .id(("format-choices", menu.index()))
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .w(select_menu::list_width(width));
    let entries = entries(prompt, menu, cx);
    let initial = entries
        .iter()
        .filter(|entry| entry.enabled)
        .position(|entry| entry.chosen);
    for (index, entry) in entries.into_iter().enumerate() {
        let pick = {
            let (handle, pick) = (handle.clone(), entry.pick.clone());
            Rc::new(move |_: &mut Window, cx: &mut App| {
                handle.update(cx, |view, cx| {
                    if let Some(prompt) = &mut view.format_prompt {
                        pick(prompt);
                        prompt.menu = None;
                        cx.notify();
                    }
                })
            })
        };
        let click = pick.clone();
        let detail = entry.detail.clone();
        let described = detail.is_some();
        let row = select_menu::choice(
            div().id(("format-choice", index)),
            theme,
            entry.chosen,
            entry.enabled,
        )
        // A described entry grows to hold its line; the note stays on the label's.
        .when(detail.is_some(), |row| {
            row.h_auto().py(rems(0.375)).items_start()
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rems(0.5))
                        // As high as the check, which then centers on the label.
                        .when(described, |line| line.h(rems(1.0)).line_height(rems(1.0)))
                        .child(div().flex_1().min_w_0().truncate().child(entry.label))
                        .when_some(entry.note, |line, note| {
                            line.child(
                                div()
                                    .flex_none()
                                    .text_size(rems(0.6875))
                                    .text_color(theme.text_muted)
                                    .child(note),
                            )
                        }),
                )
                .when_some(detail, |label, detail| {
                    label.child(
                        div()
                            .mt(rems(0.125))
                            .text_size(rems(0.75))
                            .text_color(theme.text_muted)
                            .child(detail),
                    )
                }),
        );
        list = list.child(if entry.enabled {
            popup::keyboard::item(
                row.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    click(window, cx);
                }),
                pick,
                None,
                None,
            )
            .start_at(initial)
            .into_any_element()
        } else {
            row.into_any_element()
        });
    }
    list
}
