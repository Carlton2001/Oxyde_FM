mod style;
pub use style::{button_style, ButtonVariant};

/// Corner of text action buttons, matching the fields they sit beside.
pub(crate) const ACTION_BUTTON_RADIUS: gpui::Rems = gpui::rems(0.25);

/// The geometry of a text action button (footers, prompts): one line, centered content.
/// Colors come from `button_style`.
pub(crate) fn action(button: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    use gpui::{rems, Styled};
    button
        .flex_none()
        .whitespace_nowrap()
        .flex()
        .items_center()
        .justify_center()
        .gap(rems(0.5))
        .px(rems(0.75))
        .py(rems(0.375))
        .text_size(rems(0.8125))
        .rounded(ACTION_BUTTON_RADIUS)
}

/// Mini chevron signalant qu’un bouton icône ouvre un menu, orienté vers son ouverture.
pub(crate) fn menu_chevron(up: bool, color: gpui::Hsla) -> gpui::Svg {
    use gpui::{rems, svg, Styled};
    svg()
        .path(if up {
            "icons/chevron-up.svg"
        } else {
            "icons/chevron-down.svg"
        })
        .size(rems(0.625))
        .flex_none()
        .text_color(color)
}

use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    label_size: Option<f32>,
    icon: Option<&'static str>,
    on_click: Option<Box<dyn Fn(&mut Window, &mut App) + 'static>>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            label_size: None,
            icon: None,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn label_size(mut self, size: f32) -> Self {
        self.label_size = Some(size);
        self
    }

    pub fn icon(mut self, path: &'static str) -> Self {
        self.icon = Some(path);
        self
    }

    pub fn on_click(mut self, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();

        button_style(div().id(self.id), *theme, ButtonVariant::Secondary, true)
            .flex()
            .items_center()
            .justify_center()
            .gap(rems(0.5))
            .px_3()
            .py_1()
            .h(rems(1.5))
            .rounded(ACTION_BUTTON_RADIUS)
            .border(rems(0.0625))
            .border_color(theme.border)
            // Acts on release over the button, so a press dragged away cancels it.
            .when_some(self.on_click, |container, on_click| {
                container.on_click(move |_, window, cx| on_click(window, cx))
            })
            .children(self.icon.map(|path| {
                svg()
                    .path(path)
                    .size(rems(0.875))
                    .flex_none()
                    .text_color(theme.text)
            }))
            .children(self.label.map(|label| {
                div()
                    .when_some(self.label_size, |label, size| {
                        label.text_size(rems(size / 16.0))
                    })
                    .when(self.label_size.is_none(), |label| label.text_sm())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(label)
            }))
    }
}
