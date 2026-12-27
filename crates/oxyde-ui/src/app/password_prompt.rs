//! What the windows asking a password share, for an encrypted archive or an encrypted volume:
//! the field and its refusals. Each keeps what it asks for and what the answer does.
use super::OxydeApp;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use gpui::*;

/// How a window reaches the prompt it shows.
#[derive(Clone, Copy)]
pub(crate) struct PasswordAsker {
    pub prompt: fn(&mut OxydeApp) -> Option<&mut PasswordPrompt>,
    /// Cancels when told so, else tries the typed password.
    pub answer: fn(&mut OxydeApp, bool, &mut Window, &mut Context<OxydeApp>),
}

pub(crate) struct PasswordPrompt {
    /// The previous password was refused.
    pub wrong: bool,
    /// The typed password is longer than allowed.
    pub too_long: bool,
    pub input: Entity<TextInput>,
    /// Kept as typed: an input calling back cannot be read while it updates.
    /// Each replaced copy is wiped.
    pub value: zeroize::Zeroizing<String>,
    /// The typed password is being checked.
    pub checking: bool,
    /// The eye shows the typed characters.
    pub revealed: bool,
    /// Restarts the field's shake for each refusal.
    pub shake_id: u64,
    /// The field takes the focus back at the next frame, after a refusal.
    pub refocus: std::cell::Cell<bool>,
    pub focus: FocusHandle,
    /// Cancel and unlock.
    pub controls: [FocusHandle; 2],
}

impl PasswordPrompt {
    pub(super) fn new(
        wrong: bool,
        asker: PasswordAsker,
        window: &mut Window,
        cx: &mut Context<OxydeApp>,
    ) -> Self {
        let handle = cx.entity();
        let (change, submit, cancel, menu) =
            (handle.clone(), handle.clone(), handle.clone(), handle);
        let input = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                String::new(),
                move |text, _, cx| {
                    change.update(cx, |this, _| {
                        if let Some(prompt) = (asker.prompt)(this) {
                            prompt.value = zeroize::Zeroizing::new(text.to_string());
                            prompt.too_long = false;
                        }
                    })
                },
                move |window, cx| {
                    submit.update(cx, |this, cx| (asker.answer)(this, false, window, cx))
                },
                move |window, cx| {
                    cancel.update(cx, |this, cx| (asker.answer)(this, true, window, cx))
                },
                move |input, selected, point, window, cx| {
                    menu.update(cx, |this, cx| {
                        this.open_text_context_menu(input, selected, point, window, cx)
                    })
                },
                TextInputOptions {
                    appearance: InputAppearance::Embedded,
                    ..Default::default()
                },
                window,
            )
            .password()
        });
        Self {
            wrong,
            too_long: false,
            input,
            value: Default::default(),
            checking: false,
            revealed: false,
            shake_id: 0,
            refocus: Default::default(),
            focus: cx.focus_handle(),
            controls: [cx.focus_handle(), cx.focus_handle()],
        }
    }

    /// Refused before any check: the field shakes and says why.
    pub(super) fn refuse_length(&mut self) {
        self.too_long = true;
        self.shake_id = self.shake_id.wrapping_add(1);
    }

    /// The checked password is wrong: the field shakes, empties and says so, as the path bar
    /// does. Called from a task: the field must not be updating itself.
    pub(super) fn refuse(&mut self, cx: &mut App) {
        self.checking = false;
        self.wrong = true;
        self.shake_id = self.shake_id.wrapping_add(1);
        // The Unlock button had the focus: typing again starts in the field.
        self.refocus.set(true);
        self.input
            .update(cx, |input, cx| input.set_content(String::new(), cx));
    }

    pub(crate) fn toggle_reveal(&mut self, cx: &mut App) {
        self.revealed = !self.revealed;
        let masked = !self.revealed;
        self.input
            .update(cx, |input, cx| input.set_masked(masked, cx));
    }
}
