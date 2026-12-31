//! Asking before a user theme goes: deleted, or its unsaved changes with the editor. The
//! question stands over the window, which waits for its answer.

use super::ThemeWindow;
use crate::components::client_decorations;
use crate::components::confirmation::{self, Tone};
use crate::components::dialog;
use crate::components::tool_window::footer;
use crate::elements::button::ButtonVariant;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::*;

pub(super) enum ThemePrompt {
    /// The user theme of this identifier and name.
    Delete(String, String),
    /// Escape in the editor while the draft has unsaved changes.
    Leave,
}

impl ThemeWindow {
    pub(super) fn ask_delete(
        &mut self,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(ThemePrompt::Delete(id, name), window, cx);
    }

    fn ask(&mut self, prompt: ThemePrompt, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt = Some(prompt);
        self.drag = None;
        // Cancel holds the keyboard first.
        window.focus(&self.stops.prompt_cancel, cx);
        cx.notify();
    }

    /// Back to the gallery, after asking when the draft has changes it would drop.
    pub(super) fn leave_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.as_ref().is_some_and(|draft| draft.is_modified()) {
            self.ask(ThemePrompt::Leave, window, cx);
        } else {
            self.discard_draft(cx);
        }
    }

    pub(super) fn answer_prompt(
        &mut self,
        confirm: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        if confirm {
            match prompt {
                ThemePrompt::Delete(id, _) => self.delete_theme(&id, cx),
                ThemePrompt::Leave => self.discard_draft(cx),
            }
        }
        cx.notify();
    }

    /// Tab moves between the question's two buttons while it is shown.
    pub(super) fn prompt_order(&self) -> Option<Vec<FocusHandle>> {
        self.prompt.as_ref().map(|_| {
            vec![
                self.stops.prompt_cancel.clone(),
                self.stops.prompt_confirm.clone(),
            ]
        })
    }

    pub(super) fn render_prompt(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let prompt = self.prompt.as_ref()?;
        let theme = *cx.theme();
        let mut args = FluentArgs::new();
        let name = match prompt {
            ThemePrompt::Delete(_, name) => Some(name.clone()),
            ThemePrompt::Leave => self.draft.as_ref().map(|draft| draft.name.clone()),
        };
        args.set("name", name.unwrap_or_default());
        let (icon, tone, title, question, confirm) = match prompt {
            ThemePrompt::Delete(..) => (
                "icons/trash.svg",
                Tone::Danger,
                Message::ThemeDelete,
                Message::ThemeDeleteQuestion,
                Message::ThemeDelete,
            ),
            ThemePrompt::Leave => (
                "icons/palette.svg",
                Tone::Neutral,
                Message::ThemeUnsavedTitle,
                Message::ThemeLeaveQuestion,
                Message::ThemeDiscard,
            ),
        };
        let question = cx.i18n().text_with_args(question, &args);
        let body = confirmation::body(icon, tone, question, Vec::new(), None, theme);
        let handle = cx.entity().downgrade();
        let answer = move |confirm: bool| {
            let handle = handle.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = handle.update(cx, |this, cx| this.answer_prompt(confirm, window, cx));
            }
        };
        let buttons = vec![
            self.stops.prompt_cancel.clone(),
            self.stops.prompt_confirm.clone(),
        ];
        let actions = dialog::button_row(footer(cx), buttons)
            .child(
                dialog::button(
                    "theme-prompt-cancel",
                    cx.i18n().text(Message::Cancel),
                    ButtonVariant::Secondary,
                )
                .focus(&self.stops.prompt_cancel)
                .on_press(answer(false)),
            )
            .child(
                dialog::button(
                    "theme-prompt-confirm",
                    cx.i18n().text(confirm),
                    tone.variant(),
                )
                .focus(&self.stops.prompt_confirm)
                .on_press(answer(true)),
            );
        // Not a `Modal`, which would shrink this window to its own height.
        let card = div()
            .w(rems(27.5))
            .max_w_full()
            .flex()
            .flex_col()
            .rounded(rems(0.5))
            .border(rems(0.0625))
            .border_color(theme.menu_border)
            .bg(theme.active_background)
            .shadow_lg()
            .child(
                div()
                    .px(rems(1.0))
                    .pt(rems(0.875))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(cx.i18n().text(title)),
            )
            .child(div().px(rems(1.0)).py(rems(1.0)).child(body))
            .child(actions);
        let corners = client_decorations::inner_corners(window);
        // The title bar stays reachable, to move or close the window.
        Some(
            div()
                .absolute()
                .top(rems(2.25))
                .left_0()
                .right_0()
                .bottom_0()
                .rounded_bl(corners.bottom_left)
                .rounded_br(corners.bottom_right)
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(rems(1.0))
                .bg(black().opacity(0.45))
                .child(card)
                .into_any_element(),
        )
    }
}
