use super::ThemeContext;
use crate::app::OxydeApp;
use crate::components::results_bar::ResultsBar;
use gpui::prelude::*;
use gpui::*;

impl OxydeApp {
    /// What narrows the results of a quick or advanced search, over their list: the one of
    /// the duplicates is over their groups.
    fn render_results_bar(
        &self,
        pane_id: &str,
        handle: Entity<Self>,
        cx: &App,
    ) -> Option<impl IntoElement> {
        let tab = self.state.find_pane(pane_id)?.active_tab();
        let height = tab.results()?.bar_height.clone();
        let bar = ResultsBar::new(self, tab, pane_id, handle, self.focus_handle.clone())?;
        Some(
            bar.render(cx)
                .relative()
                .border_b(rems(0.0625))
                .border_color(cx.theme().border)
                // The list under it takes the rest of the pane.
                .child(
                    canvas(
                        move |bounds, _, _| height.set(bounds.size.height.as_f32()),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                ),
        )
    }

    pub(crate) fn render_pane(
        &self,
        pane: &crate::workspace::PaneState,
        handle: Entity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::components::file_list::render_file_list;
        use crate::components::top_bar::render_top_bar;

        let p_id = pane.id.clone();
        let theme = *cx.theme();

        div()
            .id(SharedString::from(format!(
                "pane-container-{}",
                p_id.clone()
            )))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            // A press among a pane's files gives them back the keyboard the sidebar, the settings,
            // the Viewer or a filter field held: a file's own press stops before the root would
            // take it.
            .when(!pane.active_tab().is_tool(), |container| {
                let (h, pressed) = (handle.clone(), p_id.clone());
                container.capture_any_mouse_down(move |event, window, cx| {
                    h.update(cx, |this, cx| {
                        // The groups of a duplicates tab take it back when pressed.
                        if this.press_leaves_results_field(&pressed, event.position, window, cx)
                            || this.regions.sidebar.is_focused(window)
                            || this.regions.groups.is_focused(window)
                            || this.regions.settings.is_focused(window)
                            || this.regions.question.is_focused(window)
                            || this
                                .viewers
                                .values()
                                .any(|viewer| viewer.read(cx).holds_keyboard(window))
                        {
                            window.focus(&this.focus_handle, cx);
                        }
                    })
                })
            })
            // A file chooser's single tab has no strip.
            .when(self.chooser.is_none(), |container| {
                container.child(self.pane_section(
                    "tabs",
                    &p_id,
                    div().w_full().flex_none().h(crate::style::TAB_BAR_HEIGHT),
                    window,
                    cx,
                    |this, pane, app, _, cx| {
                        this.render_pane_tabs(pane, app, cx).into_any_element()
                    },
                ))
            })
            .child({
                let content = div()
                    .id(SharedString::from(format!("pane-content-{}", p_id.clone())))
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .relative()
                    .when(!pane.active_tab().is_tool(), |content| {
                        content.child(self.pane_section(
                            "navigation",
                            &p_id,
                            div().w_full().flex_none().h(crate::style::NAV_BAR_HEIGHT),
                            window,
                            cx,
                            |this, pane, app, _, cx| {
                                render_top_bar(this, pane.id.clone(), app, cx).into_any_element()
                            },
                        ))
                    })
                    .children(self.render_results_bar(&p_id, handle.clone(), cx))
                    .map(|content| {
                        if pane.active_tab().is_viewer() {
                            content.when_some(
                                self.viewers.get(&pane.active_tab().id).cloned(),
                                |content, viewer| content.child(viewer),
                            )
                        } else if pane.active_tab().is_settings() {
                            content.child(crate::components::settings::render_settings_pane(
                                self,
                                handle.clone(),
                                window,
                                cx,
                            ))
                        } else if pane.active_tab().is_duplicates() {
                            content.child(crate::components::duplicate_groups::render(
                                self,
                                &p_id,
                                handle.clone(),
                                window,
                                cx,
                            ))
                        } else {
                            content.child(self.pane_section(
                                "list",
                                &p_id,
                                div().w_full().flex_1().min_h_0(),
                                window,
                                cx,
                                |this, pane, app, window, cx| {
                                    render_file_list(this, pane.id.clone(), app, window, cx)
                                        .into_any_element()
                                },
                            ))
                        }
                    });
                if self.chooser.is_some() {
                    content
                } else {
                    self.append_pane_split_drop_zones(content, p_id.clone(), handle.clone(), theme)
                }
            })
            .into_any_element()
    }
}
