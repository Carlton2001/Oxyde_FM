//! Unmounted volume row: dimmed after the mounted drives; a left click mounts and opens
//! it, asking the password of an encrypted one, a right click opens its menu.
use super::sidebar_item_height;
use crate::app::{AfterMount, OxydeApp};
use crate::components::tooltip::hover::{HoverRegion, SharedTooltipExt};
use crate::components::tooltip::Tooltip;
use crate::i18n::{I18nContext, Message};
use crate::platform::UnmountedVolume;
use crate::theme::OxydeTheme;
use crate::workspace::SidebarItem;
use gpui::prelude::*;
use gpui::*;

/// As a mounted drive is named: the user's name, else the label, else the size.
pub(crate) fn name(volume: &UnmountedVolume, cx: &App) -> String {
    if let Some(name) = crate::format::given_volume_name(volume.volume_id.as_deref(), cx) {
        name.to_string()
    } else if volume.label.is_empty() && !volume.portable {
        crate::format::unlabeled_volume(volume.size, cx.i18n())
    } else {
        volume.label.clone()
    }
}

pub(super) fn icon(volume: &UnmountedVolume) -> &'static str {
    if volume.locked {
        "icons/lock.svg"
    } else if volume.portable {
        "icons/smartphone.svg"
    } else if volume.removable {
        "icons/usb.svg"
    } else {
        "icons/hard-drive.svg"
    }
}

pub(super) fn render(
    item: &SidebarItem,
    volume: &UnmountedVolume,
    show_tooltips: bool,
    mounting: bool,
    h: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &mut App,
) -> AnyElement {
    let label = name(volume, cx);
    let size = (volume.size > 0)
        .then(|| crate::format::format_size(volume.size, false, false, cx.i18n().language()));
    let locked = volume.locked.then(|| cx.i18n().text(Message::VolumeLocked));
    let details = [
        volume.file_system.as_deref(),
        size.as_deref(),
        locked.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let tooltip = if details.is_empty() {
        label.clone()
    } else {
        format!("{label}\n{details}")
    };
    let id = volume.id.clone();
    div()
        .id(SharedString::from(format!("sb-vol-{}", volume.id)))
        .w_full()
        .h(px(sidebar_item_height(item)))
        .px_3()
        .flex()
        .items_center()
        .hover(move |style| style.bg(theme.hover))
        .when(show_tooltips, |row| {
            row.shared_tooltip(
                h.clone(),
                HoverRegion::DirectoryTree,
                format!("volume:{}", volume.id),
                cx,
                Tooltip::text(tooltip),
            )
        })
        .on_mouse_down(MouseButton::Left, {
            let h = h.clone();
            move |_, _, cx| {
                h.update(cx, |this, cx| {
                    this.mount_volume(id.clone(), AfterMount::Open, cx)
                })
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let h = h.clone();
            let entry = item.clone();
            move |event, _, cx| super::menus::open_item_menu(&entry, h.clone(), event.position, cx)
        })
        // Keeps the label aligned with the drives, which have a chevron.
        .child(div().w_4().h_4().mr_1().flex_shrink_0())
        .child(
            div()
                .w_4()
                .h_4()
                .mr_2()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(
                    svg()
                        .path(icon(volume))
                        .size_4()
                        .text_color(theme.text_muted),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text_muted)
                .when(mounting, |label| label.opacity(0.6))
                .child(label),
        )
        .into_any_element()
}
