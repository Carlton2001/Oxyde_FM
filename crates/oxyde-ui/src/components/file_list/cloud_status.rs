use crate::elements::painted::Painting;
use crate::{i18n::Message, theme::OxydeTheme};
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::CloudStatus;

pub(super) const ICON_SIZE: Rems = rems(0.75);

/// How a status is drawn: an icon, on a disc for a file always kept on this device.
#[derive(Clone, Copy)]
pub(super) struct StatusGlyph {
    pub(super) path: &'static str,
    pub(super) color: Hsla,
    pub(super) disc: Option<Hsla>,
    /// The icon's size within the status's own.
    pub(super) scale: f32,
}

impl StatusGlyph {
    pub(super) fn shaded(self, shade: impl Fn(Hsla) -> Hsla) -> Self {
        Self {
            color: shade(self.color),
            disc: self.disc.map(shade),
            ..self
        }
    }

    pub(super) fn place(self, bounds: Bounds<Pixels>, painting: &mut Painting) {
        if let Some(disc) = self.disc {
            painting.disc(bounds, disc);
        }
        let side = painting.snapped(bounds.size.width * self.scale);
        let left = painting.centered(bounds.left(), bounds.size.width, side);
        painting.icon(self.path, painting.square(bounds, left, side), self.color);
    }
}

pub(super) fn status_glyph(status: CloudStatus, theme: &OxydeTheme) -> StatusGlyph {
    let (path, color) = match status {
        CloudStatus::OnlineOnly => ("icons/cloud.svg", theme.accent),
        CloudStatus::LocallyAvailable => ("icons/circle-check.svg", theme.success_text),
        CloudStatus::AlwaysAvailable => ("icons/check.svg", theme.active_background),
        CloudStatus::SyncPending | CloudStatus::Syncing => ("icons/refresh-cw.svg", theme.accent),
    };
    let kept = status == CloudStatus::AlwaysAvailable;
    StatusGlyph {
        path,
        color,
        disc: kept.then_some(theme.success_text),
        scale: if kept { 5.0 / 6.0 } else { 1.0 },
    }
}

pub(super) fn sized_cloud_status_icon(status: CloudStatus, theme: &OxydeTheme, size: Rems) -> Div {
    let StatusGlyph {
        path,
        color,
        disc,
        scale,
    } = status_glyph(status, theme);
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .when_some(disc, |icon, disc| icon.rounded_full().bg(disc))
        .child(
            svg()
                .path(path)
                .size(rems(size.0 * scale))
                .text_color(color),
        )
}

pub(crate) fn cloud_status_message(status: CloudStatus) -> Message {
    match status {
        CloudStatus::OnlineOnly => Message::CloudStatusOnlineOnly,
        CloudStatus::LocallyAvailable => Message::CloudStatusLocallyAvailable,
        CloudStatus::AlwaysAvailable => Message::CloudStatusAlwaysAvailable,
        CloudStatus::SyncPending => Message::CloudStatusSyncPending,
        CloudStatus::Syncing => Message::CloudStatusSyncing,
    }
}
