use super::locations::{Location, LocationKind};
use super::DuplicateWindow;
use crate::ui::components::tooltip::NativeTooltipExt;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::OxydeTheme;
use gpui::prelude::FluentBuilder;
use gpui::*;

/// The keyboard's entry, outlined inside its row: the rows' borders separate them.
fn keyboard_outline(theme: OxydeTheme) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: theme.accent,
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: crate::ui::scale::rem_pixels(rems(0.0625)),
        inset: true,
    }]
}

/// A row's lower border, which closes the keyboard's outline under its entry.
fn separator(outlined: bool, theme: OxydeTheme) -> Hsla {
    if outlined {
        theme.accent
    } else {
        theme.border
    }
}

/// Corner radius shared by the sidebar's framed blocks.
const PANEL_RADIUS: Rems = rems(0.5);
/// The rows' radius inside a framed block, inset by its border.
const PANEL_INNER_RADIUS: Rems = rems(0.4375);

impl DuplicateWindow {
    pub(super) fn render_sources(
        &self,
        theme: OxydeTheme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let section_title = |icon: &'static str, message: Message, cx: &App| {
            crate::ui::components::tool_window::section(cx.i18n().text(message), Some(icon), cx)
                .mb(rems(0.5))
        };
        let mut sidebar = div()
            .id("duplicate-sidebar")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.sources_scroll)
            .px(rems(1.25))
            .py(rems(0.8))
            .flex()
            .flex_col()
            .child(section_title(
                "icons/database.svg",
                Message::DuplicateLocations,
                cx,
            ));
        let folders: Vec<_> = self.locations.folders().collect();
        // The entry the keyboard outlines, in `location_entries` order.
        let cursor = self.keyboard_location(window);
        // An entry the keyboard just reached scrolls into view; the wheel stays free after.
        // Leaving the list forgets its entry, so coming back reveals it again.
        let reveal = self.shown_location.replace(cursor) != cursor && cursor.is_some();
        let mut folder_list = Self::panel(theme);
        for (index, location) in folders.iter().enumerate() {
            let path = location.path.clone();
            let removed = path.clone();
            let shown = oxyde_lib::utils::path_text::display(&path);
            let content = Self::location_text(location, theme).child(
                div()
                    .id(("duplicate-folder-path", index))
                    .truncate()
                    .text_size(rems(0.75))
                    .text_color(theme.text_muted)
                    .fixed_tooltip(crate::ui::components::tooltip::Tooltip::text(shown.clone()))
                    .child(shown),
            );
            let remove =
                div()
                    .id(("duplicate-remove", index))
                    .flex_none()
                    .size(rems(1.5))
                    .rounded(rems(0.25))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!self.running, |button| {
                        button.hover(move |s| s.bg(theme.control_hover))
                    })
                    .native_tooltip(crate::ui::components::tooltip::Tooltip::text(
                        cx.i18n().text(Message::DuplicateRemoveFolder),
                    ))
                    // The press stays on the button: it does not check the row.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if !this.running {
                            this.locations.remove(&removed);
                            cx.notify();
                        }
                    }))
                    .child(svg().path("icons/x.svg").size(rems(0.875)).text_color(
                        if self.running {
                            theme.icon_disabled
                        } else {
                            theme.text_muted
                        },
                    ));
            let outlined = cursor == Some(index);
            folder_list = folder_list.child(
                self.location_row(
                    ("duplicate-folder", index),
                    location,
                    outlined.then_some(reveal),
                    theme,
                    cx,
                )
                .when(index == 0, |row| row.rounded_t(PANEL_INNER_RADIUS))
                .border_b(rems(0.0625))
                .border_color(separator(outlined, theme))
                .child(content)
                .child(remove),
            );
        }
        let can_add = !self.running;
        folder_list = folder_list.child(
            div()
                .id("duplicate-add-folder")
                .when(folders.is_empty(), |row| row.rounded_t(PANEL_INNER_RADIUS))
                .rounded_b(PANEL_INNER_RADIUS)
                .flex_none()
                .when(cursor == Some(folders.len()), |row| {
                    self.cursor_outline(row, reveal, theme)
                })
                .px(rems(0.75))
                .py(rems(0.5))
                .flex()
                .items_center()
                .gap(rems(0.75))
                .bg(theme.active_background)
                .text_color(if can_add {
                    theme.text
                } else {
                    theme.text_muted
                })
                .when(can_add, |row| row.hover(move |s| s.bg(theme.hover)))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    // A click leaves no focus on the row, whose Enter would ask again once
                    // the chooser closes: Enter searches, as before the click.
                    if !event.is_keyboard() {
                        window.focus(&this.focus, cx);
                    }
                    this.choose_folder(window, cx)
                }))
                .child(
                    svg()
                        .path("icons/folder-plus.svg")
                        .size(rems(0.875))
                        .flex_none()
                        .text_color(if can_add {
                            theme.text
                        } else {
                            theme.icon_disabled
                        }),
                )
                .child(cx.i18n().text(Message::DuplicateAddFolder)),
        );
        let keys = cx.entity().downgrade();
        let mut lists = div()
            .id("duplicate-locations")
            .track_focus(&self.locations_focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let taken = keys
                    .update(cx, |view, cx| {
                        view.location_key(&event.keystroke, window, cx)
                    })
                    .unwrap_or(false);
                if taken {
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .child(Self::list_label(Message::DuplicateFolders, theme, cx))
            .child(folder_list);

        let drives: Vec<_> = self.locations.drives().collect();
        if !drives.is_empty() {
            let mut drive_list = Self::panel(theme);
            for (index, location) in drives.iter().enumerate() {
                let outlined = cursor == Some(folders.len() + 1 + index);
                drive_list = drive_list.child(
                    self.location_row(
                        ("duplicate-drive", index),
                        location,
                        outlined.then_some(reveal),
                        theme,
                        cx,
                    )
                    .when(index == 0, |row| row.rounded_t(PANEL_INNER_RADIUS))
                    .when(index + 1 == drives.len(), |row| {
                        row.rounded_b(PANEL_INNER_RADIUS)
                    })
                    .when(index + 1 < drives.len(), |row| {
                        row.border_b(rems(0.0625))
                            .border_color(separator(outlined, theme))
                    })
                    .child(Self::location_text(location, theme)),
                );
            }
            lists = lists
                .child(Self::list_label(Message::DuplicateDrives, theme, cx).mt(rems(1.0)))
                .child(drive_list);
        }
        sidebar = sidebar.child(lists);
        if self.locations.selected_drives() > 1 {
            sidebar = sidebar.child(
                div()
                    .flex_none()
                    .p(rems(0.75))
                    .mt(rems(0.5))
                    .rounded(PANEL_RADIUS)
                    .border(rems(0.0625))
                    .border_color(theme.warning_border)
                    .bg(theme.warning_background)
                    .text_color(theme.warning_text)
                    .child(cx.i18n().text(Message::DuplicateWarning)),
            );
        }
        sidebar = sidebar.child(div().mt(rems(1.75)).child(section_title(
            "icons/settings-2.svg",
            Message::DuplicateSettings,
            cx,
        )));
        let mut options = div()
            .flex_none()
            .rounded(PANEL_RADIUS)
            .border(rems(0.0625))
            .border_color(theme.border)
            .bg(theme.header)
            .p(rems(0.75))
            .flex()
            .flex_col()
            .gap(rems(0.6));
        for (index, message) in [
            Message::DuplicateName,
            Message::DuplicateSize,
            Message::DuplicateContent,
        ]
        .into_iter()
        .enumerate()
        {
            let checked = self.options[index];
            options = options.child(
                div()
                    .id(("criterion", index))
                    .track_focus(&self.option_focus[index])
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(rems(0.5))
                    .child(crate::ui::elements::focus_ring::focus_ring(
                        crate::ui::elements::checkbox::checkbox(theme, checked, false),
                        crate::ui::elements::focus_ring::keyboard_focused(
                            &self.option_focus[index],
                            window,
                        ),
                        false,
                        theme,
                    ))
                    .child(cx.i18n().text(message))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.running {
                            this.options[index] = !this.options[index];
                            let options = this.options;
                            let _ = this.owner.update(cx, |owner, cx| {
                                owner.config.duplicate_search_options =
                                    Some(serde_json::json!(options));
                                owner.save_preferences(cx);
                            });
                            cx.notify();
                        }
                    })),
            );
        }
        sidebar.child(options)
    }

    /// The frame holding a list of locations.
    fn panel(theme: OxydeTheme) -> Div {
        div()
            .flex_none()
            .rounded(PANEL_RADIUS)
            .border(rems(0.0625))
            .border_color(theme.border)
            .overflow_hidden()
    }

    /// The name above a list of locations.
    fn list_label(message: Message, theme: OxydeTheme, cx: &App) -> Div {
        div()
            .mb(rems(0.375))
            .text_size(rems(0.75))
            .text_color(theme.text_muted)
            .child(cx.i18n().text(message))
    }

    /// The keyboard's entry: outlined, and scrolled into view when `reveal`.
    fn cursor_outline(&self, row: Stateful<Div>, reveal: bool, theme: OxydeTheme) -> Stateful<Div> {
        let scroll = self.sources_scroll.clone();
        row.shadow(keyboard_outline(theme))
            .relative()
            .when(reveal, |row| {
                row.child(
                    canvas(
                        move |bounds, window, _| {
                            crate::ui::components::popup::keyboard::reveal(
                                &scroll,
                                bounds,
                                window.rem_size(),
                            );
                            // A refresh is dropped while drawing: the next frame shows it.
                            window.on_next_frame(|window, _| window.refresh());
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
    }

    /// A location's row, checked by a click: its box and icon, before what the caller adds.
    /// `cursor` marks the keyboard's entry, and whether to scroll it into view.
    fn location_row(
        &self,
        id: impl Into<ElementId>,
        location: &Location,
        cursor: Option<bool>,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let checked = self.locations.is_selected(&location.path);
        let target = location.path.clone();
        let icon = match location.kind {
            LocationKind::Drive => location.drive_icon,
            LocationKind::Tab => "icons/app-window.svg",
            LocationKind::Added => "icons/folder.svg",
        };
        div()
            .id(id)
            .flex_none()
            .when_some(cursor, |row, reveal| {
                self.cursor_outline(row, reveal, theme)
            })
            .px(rems(0.75))
            .py(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.625))
            .bg(theme.active_background)
            .when(!self.running, |row| row.hover(move |s| s.bg(theme.hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.running {
                    this.locations.toggle(&target);
                    cx.notify();
                }
            }))
            .child(crate::ui::elements::checkbox::checkbox(
                theme, checked, false,
            ))
            .child(
                div()
                    .id("duplicate-location-icon")
                    .flex_none()
                    .when(location.kind == LocationKind::Tab, |icon| {
                        icon.native_tooltip(crate::ui::components::tooltip::Tooltip::text(
                            cx.i18n().text(Message::DuplicateOpenTab),
                        ))
                    })
                    .child(svg().path(icon).size(rems(0.875)).text_color(theme.text)),
            )
    }

    /// A location's name over its media and disk badges.
    fn location_text(location: &Location, theme: OxydeTheme) -> Div {
        let badge = |text: SharedString, background: Hsla, color: Hsla| {
            div()
                .rounded(rems(0.2))
                .px(rems(0.35))
                .py(rems(0.0625))
                .text_size(rems(0.625))
                .bg(background)
                .text_color(color)
                .child(text)
        };
        let (media, physical) = location
            .disk
            .split_once("  ")
            .unwrap_or((location.disk.as_str(), ""));
        let media_name = if media.contains("SSD") {
            "SSD"
        } else if media.contains("HDD") {
            "HDD"
        } else {
            media
        };
        let media_background = if media.contains("SSD") {
            theme.media_ssd
        } else if media.contains("HDD") {
            theme.media_hdd
        } else if location.drive_icon == "icons/usb.svg" {
            theme.media_removable
        } else if location.drive_icon == "icons/network.svg" {
            theme.media_network
        } else {
            theme.badge_surface
        };
        let mut badges = div().flex().items_center().gap(rems(0.375));
        if !media_name.is_empty() {
            badges = badges.child(
                badge(
                    media_name.to_string().into(),
                    media_background,
                    theme.text_on_badge,
                )
                .font_weight(FontWeight::MEDIUM),
            );
        }
        if !physical.is_empty() {
            // Linux device names are lowercase: `NVME1N1` would name nothing.
            let physical = if cfg!(target_os = "windows") {
                physical.to_uppercase()
            } else {
                physical.to_string()
            };
            badges = badges.child(badge(
                physical.into(),
                theme.badge_surface,
                theme.text_muted,
            ));
        }
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rems(0.2))
            .child(div().truncate().child(location.name()))
            .child(badges)
    }
}
