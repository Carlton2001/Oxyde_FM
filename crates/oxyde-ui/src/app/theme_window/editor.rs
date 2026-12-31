//! The editor of a user theme: its name and six seed colors, explained and adjusted.

use super::miniature::miniature;
use super::{PickerPart, ThemeWindow};
use crate::elements::color_picker::{color_field, hue_strip, Hsv};
use crate::elements::segmented::outline;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::{contrast, OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;

/// Label and role of each seed, in `ThemeSeed::colors` order.
const SEEDS: [(Message, Message); 6] = [
    (
        Message::ThemeColorBackground,
        Message::ThemeColorBackgroundDescription,
    ),
    (
        Message::ThemeColorActiveBackground,
        Message::ThemeColorActiveBackgroundDescription,
    ),
    (
        Message::ThemeColorSidebar,
        Message::ThemeColorSidebarDescription,
    ),
    (
        Message::ThemeColorSurface,
        Message::ThemeColorSurfaceDescription,
    ),
    (Message::ThemeColorText, Message::ThemeColorTextDescription),
    (
        Message::ThemeColorAccent,
        Message::ThemeColorAccentDescription,
    ),
];

/// Narrower, in rems, the picker shrinks and only the edited seed tells its role.
const WIDE: f32 = 46.0;

/// Below this ratio against a pane, text stops meeting WCAG AA.
const TEXT_CONTRAST: f32 = 4.5;

/// Outlined as the segmented groups, so a swatch of the window's own background still shows.
fn swatch(color: u32, theme: OxydeTheme) -> Div {
    div()
        .size(rems(1.75))
        .flex_none()
        .rounded_md()
        .bg(rgb(color))
        .border(rems(0.0625))
        .border_color(outline(theme))
}

fn described(label: SharedString, description: Option<SharedString>, theme: OxydeTheme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().child(label))
        .when_some(description, |column, description| {
            column.child(
                div()
                    .text_size(rems(0.75))
                    .text_color(theme.text_muted)
                    .child(description),
            )
        })
}

/// Worst contrast of the text seed against the four pane seeds.
fn text_contrast(colors: [u32; 6]) -> f32 {
    let text: Hsla = rgb(colors[4]).into();
    colors[..4]
        .iter()
        .map(|pane| contrast(text, rgb(*pane).into()))
        .fold(f32::INFINITY, f32::min)
}

impl ThemeWindow {
    /// `width` is the room it has, in rems. One line per seed with its role, beside a miniature and the picker of the edited one.
    pub(super) fn render_editor(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let wide = width >= WIDE;
        let Some(draft) = &self.draft else {
            return div();
        };
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let handle = cx.entity().downgrade();
        let rows = SEEDS
            .iter()
            .enumerate()
            .map(|(index, (label, description))| {
                let select = handle.clone();
                div()
                    .id(("theme-seed", index))
                    .flex()
                    .items_center()
                    .gap(rems(0.75))
                    .px(rems(0.5))
                    .py(rems(0.375))
                    .rounded_md()
                    .when(draft.active == index, |row| row.bg(theme.selected))
                    .when(draft.active != index, |row| {
                        row.hover(|row| row.bg(theme.menu_hover))
                    })
                    .child(swatch(draft.colors[index], theme))
                    .child(described(
                        i18n.text(*label),
                        (wide || draft.active == index).then(|| i18n.text(*description)),
                        theme,
                    ))
                    .child(
                        div()
                            .w(rems(6.5))
                            .flex_none()
                            .font_family("JetBrains Mono")
                            .child(draft.hex_inputs[index].clone()),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let _ = select.update(cx, |this, cx| this.select_color(index, cx));
                    })
            });
        let (field_press, field_key) = (handle.clone(), handle.clone());
        let (hue_press, hue_key) = (handle.clone(), handle.clone());
        let ratio = text_contrast(draft.colors);
        let picker = div()
            .w(rems(if wide { 18.0 } else { 14.0 }))
            .flex_none()
            .flex()
            .flex_col()
            .gap(rems(0.75))
            .child(miniature(draft.colors, rems(6.5), theme))
            .child(
                color_field(
                    "theme-picker-field",
                    draft.hsv,
                    self.field_bounds.clone(),
                    &self.stops.field,
                    window,
                    theme,
                    move |position, _, cx| {
                        let _ = field_press.update(cx, |this, cx| {
                            this.press_picker(PickerPart::Field, position, cx)
                        });
                    },
                    move |hsv, _, cx| {
                        let _ = field_key.update(cx, |this, cx| this.set_hsv(hsv, cx));
                    },
                )
                .h(rems(10.5))
                .w_full(),
            )
            .child(
                hue_strip(
                    "theme-picker-hue",
                    draft.hsv.h,
                    self.hue_bounds.clone(),
                    &self.stops.hue,
                    window,
                    theme,
                    move |position, _, cx| {
                        let _ = hue_press.update(cx, |this, cx| {
                            this.press_picker(PickerPart::Hue, position, cx)
                        });
                    },
                    move |h, _, cx| {
                        let _ = hue_key.update(cx, |this, cx| {
                            let hsv = this.draft.as_ref().map(|draft| draft.hsv);
                            if let Some(hsv) = hsv {
                                this.set_hsv(Hsv { h, ..hsv }, cx);
                            }
                        });
                    },
                )
                .w_full(),
            )
            .child(
                div()
                    .text_size(rems(0.75))
                    .text_color(theme.text_muted)
                    .child(i18n.text(Message::ThemePickerHint)),
            )
            .when(ratio < TEXT_CONTRAST, |picker| {
                let mut args = FluentArgs::new();
                args.set("ratio", format!("{ratio:.1}"));
                picker.child(
                    div()
                        .text_size(rems(0.75))
                        .text_color(theme.warning_text)
                        .child(i18n.text_with_args(Message::ThemeContrastLow, &args)),
                )
            });
        div()
            .flex()
            .items_start()
            .gap(rems(1.5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rems(0.875))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.75))
                            .pl(rems(0.5))
                            .child(div().flex_none().child(i18n.text(Message::ThemeName)))
                            .child(div().flex_1().min_w_0().child(draft.name_input.clone())),
                    )
                    .child(div().flex().flex_col().gap(rems(0.125)).children(rows))
                    .child(
                        div()
                            .px(rems(0.5))
                            .text_size(rems(0.75))
                            .text_color(theme.text_muted)
                            .child(i18n.text(Message::ThemeIntro)),
                    ),
            )
            .child(picker)
    }
}
