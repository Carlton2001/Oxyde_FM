//! The settings, in a pane of their own at the left of the panes, opened from the title
//! bar's logo: one column of settings, a row with choices unfolding them under it.
mod about;
mod columns;
mod compression;
mod controls;
mod data_actions;
mod default_format;
mod integration;
mod measure;
mod panel;
mod space_viewer;
mod unfolded;

pub(crate) use data_actions::render_settings_confirmation;

use crate::ui::app::OxydeApp;
use crate::ui::i18n::I18nContext;
use crate::ui::theme::ThemeContext;
use gpui::*;

/// A row whose choices unfold under it, one at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsPicker {
    Language,
    Date,
    Compression,
    Integration,
    SpaceViewer,
}

pub(crate) fn render_settings_pane(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    panel::render(view, handle, window, cx).into_any_element()
}

/// The width the settings open at: their widest row in the language shown.
pub(crate) fn settings_width(window: &Window, cx: &App) -> Pixels {
    let measure = measure::Measure::new(window, cx.i18n(), *cx.theme());
    crate::ui::scale::rem_pixels(rems(measure.pane(&columns::rows(cx))))
}
