//! The field that narrows what a search found, over the groups of duplicates too.
use super::OxydeApp;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::i18n::{I18nContext, Message};
use gpui::*;

impl OxydeApp {
    /// Before each frame, gives the searches shown their filter field.
    pub(in crate::app) fn prepare_results_fields(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut fieldless = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            let tab = pane.active_tab();
            if let Some(results) = tab.results().filter(|results| results.input.is_none()) {
                fieldless.push((tab.id.clone(), results.text.clone()));
            }
        });
        for (id, text) in fieldless {
            let (changed, files) = (id.clone(), self.focus_handle.clone());
            let input = self.new_results_field(text, files, window, cx, move |this, text, cx| {
                this.change_results_text(&changed, text, cx)
            });
            if let Some(results) = self.tab_mut(&id).and_then(|tab| tab.results_mut()) {
                results.input = input;
            }
        }
    }

    /// The field, whose Enter and Escape give the keyboard to `back`.
    pub(in crate::app) fn new_results_field(
        &self,
        text: String,
        back: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Self, String, &mut Context<Self>) + 'static,
    ) -> Option<Entity<TextInput>> {
        let handle = self.handle.clone()?;
        let changed = handle.clone();
        let (enter, escape) = (back.clone(), back);
        Some(cx.new(|cx| {
            TextInput::new(
                cx,
                cx.i18n().text(Message::ResultsFilter),
                text,
                move |text, _, cx| {
                    let text = text.to_owned();
                    changed.update(cx, |this, cx| change(this, text, cx));
                },
                move |window, cx| window.focus(&enter, cx),
                move |window, cx| window.focus(&escape, cx),
                move |input, selected, position, window, cx| {
                    handle.update(cx, |this, cx| {
                        this.open_text_context_menu(input, selected, position, window, cx)
                    });
                },
                TextInputOptions {
                    appearance: InputAppearance::Embedded,
                    clearable: true,
                    search: true,
                    ..Default::default()
                },
                window,
            )
        }))
    }

    /// Whether a press at `position` is among the files of `pane_id` while the filter field of a
    /// search holds the keyboard: the files take it, for Delete, Enter or the arrows.
    pub(in crate::app) fn press_leaves_results_field(
        &self,
        pane_id: &str,
        position: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> bool {
        let among_files = self.list_bounds.get(pane_id).is_some_and(|bounds| {
            bounds.contains(&point(position.x.as_f32(), position.y.as_f32()))
        });
        let mut focused = false;
        self.state.layout.visit_panes(&mut |pane| {
            let field = pane.active_tab().results_field();
            focused |= field.is_some_and(|field| field.read(cx).focus_handle.is_focused(window));
        });
        among_files && focused
    }

    /// Gives the keyboard to the filter field of the search shown in `pane_id`.
    pub(in crate::app) fn focus_results_field(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self
            .state
            .find_pane(pane_id)
            .and_then(|pane| pane.active_tab().results_field().cloned());
        if let Some(input) = input {
            self.activate_pane(pane_id, cx);
            window.focus(&input.read(cx).focus_handle.clone(), cx);
            cx.notify();
        }
    }
}
