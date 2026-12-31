//! Width of the settings' pane when it opens, from the translated labels and the
//! controls that follow them, so no label is cut in any language. Each length mirrors
//! the geometry of `controls.rs` and `panel.rs`.
use crate::i18n::{I18n, Message};
use crate::theme::OxydeTheme;
use gpui::*;

/// A row's margins (2 × 0.375 rem), its icon (0.875) and the gap after it (0.5).
const ROW_LEAD: f32 = 0.375 * 2.0 + 0.875 + 0.5;
/// The gap between the label and what ends the row.
const GAP: f32 = 0.5;
/// A trailing chevron or external link icon.
const TRAILING_ICON: f32 = 0.875;
/// `elements::toggle`: a 1 rem thumb and its 0.875 rem travel.
const TOGGLE: f32 = 1.875;
/// `elements::stepper` around its value: two 1.5 rem buttons, the segmented frame's
/// padding, gaps and outline (2 × (0.125 + 0.125 + 0.0625)).
const STEPPER_FRAME: f32 = 1.5 * 2.0 + 0.625;
/// The stepper's value: at least 3.25 rem, its text inside 2 × 0.375 rem margins.
const STEPPER_VALUE_MIN: f32 = 3.25;
const STEPPER_VALUE_MARGIN: f32 = 0.375 * 2.0;
/// Narrowest column, so short languages keep room for the unfolded choices.
const COLUMN_MIN: f32 = 17.5;
/// The pane's margins around the column (`panel::PADDING` on each side) and the
/// scrollbar's rail, which the column keeps once it overflows.
const PANE_CHROME: f32 = super::panel::PADDING * 2.0 + 0.75;
/// Room left between the widest row's label and its control, so the column breathes.
const EASE: f32 = 2.5;
/// Settings text: 0.8125 rem.
const TEXT_SIZE: f32 = 0.8125;

/// What ends a row after its label.
#[derive(Clone)]
pub(super) enum Trailing {
    Nothing,
    Icon,
    Toggle,
    /// A stepper showing at most this value.
    Stepper(SharedString),
}

pub(super) struct Measure<'a> {
    window: &'a Window,
    i18n: &'a I18n,
    font: Font,
    theme: OxydeTheme,
}

impl<'a> Measure<'a> {
    pub(super) fn new(window: &'a Window, i18n: &'a I18n, theme: OxydeTheme) -> Self {
        let mut font = window.text_style().font();
        font.family = "Inter".into();
        font.weight = crate::style::DEFAULT_FONT_WEIGHT;
        Self {
            window,
            i18n,
            font,
            theme,
        }
    }

    /// Width of `text` in rems.
    fn text(&self, text: SharedString) -> f32 {
        let run = TextRun {
            len: text.len(),
            font: self.font.clone(),
            color: self.theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.window.text_system().shape_line(
            text,
            crate::scale::rem_pixels(rems(TEXT_SIZE)),
            &[run],
            None,
        );
        line.width.as_f32() / crate::scale::rem_pixels(rems(1.0)).as_f32()
    }

    fn row(&self, label: Message, trailing: &Trailing) -> f32 {
        let end = match trailing {
            Trailing::Nothing => 0.0,
            Trailing::Icon => GAP + TRAILING_ICON,
            Trailing::Toggle => GAP + TOGGLE,
            Trailing::Stepper(value) => {
                GAP + STEPPER_FRAME
                    + (self.text(value.clone()) + STEPPER_VALUE_MARGIN).max(STEPPER_VALUE_MIN)
            }
        };
        ROW_LEAD + self.text(self.i18n.text(label)) + end
    }

    /// The pane's width in rems: its widest row, some room and its margins.
    pub(super) fn pane(&self, rows: &[(Message, Trailing)]) -> f32 {
        rows.iter()
            .map(|(label, trailing)| self.row(*label, trailing))
            .fold(COLUMN_MIN, f32::max)
            + EASE
            + PANE_CHROME
    }
}
