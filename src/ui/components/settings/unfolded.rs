//! The choices a row unfolds under it.
use super::{controls::choice, SettingsPicker};
use crate::ui::app::OxydeApp;
use crate::ui::format::{date_format, DateFormat};
use crate::ui::i18n::{I18nContext, Language, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The row unfolded, with its choices, until that row takes them.
pub(super) type Unfolded = Option<(SettingsPicker, Vec<AnyElement>)>;

/// The choices of `kind`'s row, when it is the one unfolded.
pub(super) fn take(unfolded: &mut Unfolded, kind: SettingsPicker) -> Option<Vec<AnyElement>> {
    match unfolded.take() {
        Some((open, choices)) if open == kind => Some(choices),
        other => {
            *unfolded = other;
            None
        }
    }
}

/// Each language named in itself, so it can be found from any other.
const LANGUAGES: [(Language, &str); 5] = [
    (Language::French, "Français"),
    (Language::English, "English"),
    (Language::German, "Deutsch"),
    (Language::Spanish, "Español"),
    (Language::Italian, "Italiano"),
];

const DATE_FORMATS: [(DateFormat, Message); 3] = [
    (DateFormat::Us, Message::DateFormatUs),
    (DateFormat::European, Message::DateFormatEuropean),
    (DateFormat::Iso, Message::DateFormatIso),
];

pub(super) fn choices(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    kind: SettingsPicker,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> Vec<AnyElement> {
    let theme = *cx.theme();
    match kind {
        SettingsPicker::Language => LANGUAGES
            .map(|(id, label)| {
                let handle = handle.clone();
                choice(
                    id.as_str(),
                    label.into(),
                    view.language == id,
                    theme,
                    move |cx| {
                        handle.update(cx, |view, cx| {
                            view.set_language(id, cx);
                            cx.notify();
                        });
                    },
                )
                .into_any_element()
            })
            .into(),
        SettingsPicker::Date => {
            let current = date_format(cx);
            DATE_FORMATS
                .map(|(format, label)| {
                    let handle = handle.clone();
                    choice(
                        format.as_str(),
                        cx.i18n().text(label),
                        current == format,
                        theme,
                        move |cx| {
                            handle.update(cx, |view, cx| view.set_date_format(format, cx));
                        },
                    )
                    .into_any_element()
                })
                .into()
        }
        // Its format list opens from here, as a surface of its own.
        SettingsPicker::Compression => {
            super::compression::compression_table(view, handle, window, cx)
        }
        SettingsPicker::Integration => super::integration::integration_choices(view, handle, cx),
        SettingsPicker::SpaceViewer => {
            super::space_viewer::space_viewer_choices(view, handle, window, cx)
        }
    }
}
