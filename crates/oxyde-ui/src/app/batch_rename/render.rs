//! The window: rules, names and footer, with the keys and drops they share.
use super::controls::{glyph, icon_button};
use super::sources::Depth;
use super::state::Filter;
use super::{BatchRenameWindow, ICON};
use crate::app::FileDragData;
use crate::components::{client_decorations, dialog, scroll_area, tool_window};
use crate::elements::button::ButtonVariant;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;

/// The bar over the rules or the names, as a pane's.
fn bar(theme: OxydeTheme) -> Div {
    div()
        .flex_none()
        .h(crate::style::NAV_BAR_HEIGHT)
        .flex()
        .items_center()
        .bg(theme.surface)
        .border_b(rems(0.0625))
        .border_color(theme.border)
}

impl BatchRenameWindow {
    fn render_rules_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let header = bar(*cx.theme());
        let header = if let Some(input) = self.naming.clone() {
            let (save, cancel) = (
                cx.i18n().text(Message::BatchSaveRecipe),
                cx.i18n().text(Message::Cancel),
            );
            header
                .px(rems(0.25))
                .gap(rems(0.25))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(crate::components::input::BAR_FIELD_HEIGHT)
                        .child(input),
                )
                .child(icon_button(
                    "batch-name-save",
                    "icons/check.svg",
                    save,
                    true,
                    cx,
                    |this, window, cx| this.save_named(window, cx),
                ))
                .child(icon_button(
                    "batch-name-cancel",
                    "icons/x.svg",
                    cancel,
                    true,
                    cx,
                    |this, window, cx| {
                        this.naming = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    },
                ))
        } else {
            let recipes = cx.i18n().text(Message::BatchRuleset);
            let recipes = self.recipe_name.clone().map_or(recipes, Into::into);
            let recipes = self.bar_menu("batch-recipes", "icons/layers.svg", recipes, false, cx);
            header.child(recipes.flex_shrink(1.0))
        };
        let (title, add) = (
            cx.i18n().text(Message::BatchRules),
            cx.i18n().text(Message::BatchAddRule),
        );
            .pt(rems(0.625))
        let title = tool_window::section(title, Some("icons/list-ordered.svg"), cx);
        let section = div()
            .flex_none()
            .px(rems(1.0))
            .pb(rems(0.5))
            .flex()
            .items_center()
            .gap(rems(0.5))
            .child(title.flex_1().min_w_0())
            .child(self.menu_button("batch-rule", "icons/plus.svg", add, cx));
        let rules = self.render_rules(window, cx);
        let options = self.render_options(cx);
        let area = scroll_area::scroll_area(
            "batch-rules-scroll",
            div().flex_1(),
            div()
                .id("batch-rules-area")
                .flex_1()
                .px(rems(1.0))
                .pb(rems(1.0))
                .child(rules)
                .child(options),
            false,
            window,
            cx,
        );
        div()
            .w(px(self.rules_shown_width()))
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(section)
            .child(area)
    }

    fn render_names_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = *cx.theme();
        let filter = format!(
            "{} ({})",
            cx.i18n().text(self.filter.label()),
            self.number(self.visible.len(), cx)
        );
        let add = cx.i18n().text(Message::BatchAddToList);
        let reading = self.adding.is_some();
        // Lit while it hides rows.
        let filtered = self.filter != Filter::All;
        let banner = self.render_banner(cx);
        let bannered = banner.is_some();
        let header = bar(theme)
            .when(!self.paths.is_empty(), |header| {
                header.child(self.bar_menu(
                    "batch-filter",
                    "icons/funnel.svg",
                    filter,
                    filtered,
                    cx,
                ))
                        .px(rems(0.5))
            })
            .when(reading, |header| {
                header.child(
                    div()
                        .text_color(theme.text_muted)
                        .child(cx.i18n().text(Message::FolderLoading)),
                )
            })
            .child(div().flex_1())
            .child(self.bar_menu("batch-add", "icons/plus.svg", add, false, cx));
        let panel = div()
            .id("batch-names")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(theme.drag_hover))
            .drag_over::<FileDragData>(move |style, data, _, _| {
                if data.from_trash {
                    style
                } else {
                    style.bg(theme.drag_hover)
                }
            })
            .on_drop(cx.listener(|this, data: &ExternalPaths, _, cx| {
                this.add(data.paths().to_vec(), Depth::Itself, cx);
            }))
            .on_drop(cx.listener(|this, data: &FileDragData, _, cx| {
                if data.from_trash {
                    return;
                }
                let decode = |path: &String| oxyde_core::utils::path_text::decode(path);
                let paths = data.paths.iter().map(decode);
                let paths = paths.filter(|path| path.is_absolute()).collect();
                this.add(paths, Depth::Itself, cx);
            }))
            .child(header)
            .children(banner);
        let panel = if self.paths.is_empty() {
            panel.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(rems(1.0))
                    .text_color(theme.text_muted)
                    .child(
                        svg()
                            .path("icons/files.svg")
                            .size(rems(3.0))
                            .text_color(theme.icon_disabled),
                    )
                    .child(
                        div()
                            .max_w(rems(22.0))
                            .text_center()
                            .child(cx.i18n().text(Message::BatchEmpty)),
                    ),
            )
        } else {
            panel
                .child(self.render_header(bannered, cx))
                .child(self.render_list(cx))
                .children(self.render_steps(cx))
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(panel)
    }

    /// Where the batch is: read, to correct, ready or being renamed.
    fn render_status(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = *cx.theme();
        let i18n = cx.i18n();
        let status = div()
            .id("batch-status")
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(rems(0.5))
            .tabular_figures();
        let steps = |message, progress: &oxyde_fs::commands::batch_rename::Progress| {
            let (done, total) = progress.counts()?;
            let mut args = FluentArgs::new();
            args.set("done", self.number(done.min(total), cx));
            args.set("total", self.number(total, cx));
            Some(i18n.text_with_args(message, &args))
        };
        let muted = |text: SharedString| div().text_color(theme.text_muted).child(text);
        if let Some(progress) = &self.publishing {
            let text = steps(Message::BatchPublishing, progress);
            return status.children(text.map(muted));
        }
        if self.computing {
            let text = steps(Message::BatchReading, &self.progress);
            return status.children(text.map(muted));
        }
        let problems = self.count(Filter::Problems);
        let broken = self.evaluation.recipe_error.is_some();
        if problems > 0 || broken {
            let mut args = FluentArgs::new();
            args.set("count", problems as i64);
            args.set("number", self.number(problems, cx));
            let text = if broken {
                i18n.text(Message::BatchRuleToFix)
            } else {
                i18n.text_with_args(Message::BatchProblems, &args)
            };
            return status.child(
                div()
                    .id("batch-problems")
                    .flex()
                    .items_center()
                    .gap(rems(0.5))
                    .px(rems(0.375))
                    .py(rems(0.1875))
                    .ml(rems(-0.375))
                    .rounded(rems(0.25))
                    .text_color(theme.error)
                    .tab_index(0)
                    .focus_visible(move |style| style.bg(theme.control_hover))
                    .hover(move |style| style.bg(theme.control_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.go_to_problem(window, cx)))
                    .child(glyph("icons/triangle-exclamation-point.svg", theme.error))
                    .child(div().truncate().child(text)),
            );
        }
        if self.paths.is_empty() {
            return status;
        }
        let included = (0..self.paths.len()).filter(|row| self.is_included(*row));
        let mut args = FluentArgs::new();
        let (changed, included) = (self.evaluation.changed(), included.count());
        args.set("count", changed as i64);
        args.set("number", self.number(changed, cx));
        args.set("total", self.number(included, cx));
        status.child(muted(i18n.text_with_args(Message::BatchReady, &args)))
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> Div {
        let running = self.publishing.is_some();
        let changed = self.evaluation.changed();
        let mut args = FluentArgs::new();
        args.set("count", changed as i64);
        args.set("number", self.number(changed, cx));
        let rename = if self.ready() {
            cx.i18n().text_with_args(Message::BatchApply, &args)
        } else {
            cx.i18n().text(Message::Rename)
        };
        let this = cx.entity().downgrade();
        let (reset, close, submit) = (this.clone(), this.clone(), this);
        dialog::button_row(tool_window::footer(cx), self.footer_focus.to_vec())
            .child(
                dialog::button(
                    "batch-reset",
                    cx.i18n().text(Message::AdvancedReset),
                    ButtonVariant::Secondary,
                )
                .focus(&self.footer_focus[0])
                .enabled(self.can_reset())
                .on_press(move |window, cx| {
                    let _ = reset.update(cx, |this, cx| this.reset(window, cx));
                }),
            )
            .child(self.render_status(cx))
            .child(
                dialog::button(
                    "batch-close",
                    cx.i18n().text(if running {
                        Message::BatchStop
                    } else {
                        Message::Close
                    }),
                    ButtonVariant::Secondary,
                )
                .focus(&self.footer_focus[1])
                .on_press(move |window, cx| {
                    let _ = close.update(cx, |this, cx| match &this.publishing {
                        Some(progress) => progress.cancel(),
                        None => this.close(window, cx),
                    });
                }),
            )
            .child(
                dialog::button("batch-apply", rename, ButtonVariant::Primary)
                    .icon(ICON)
                    .focus(&self.footer_focus[2])
                    .enabled(self.ready() || self.correcting || self.has_typed_name(cx))
                    .on_press(move |window, cx| {
                        let _ = submit.update(cx, |this, cx| this.submit(false, window, cx));
                    }),
            )
    }
}

impl Render for BatchRenameWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let title = cx.i18n().text(Message::BatchHeading);
        window.set_window_title(title.as_ref());
        if let Some(owner) = self.owner.upgrade() {
            window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        }
        self.rem_px = window.rem_size().as_f32();
        self.viewport_width = client_decorations::content_bounds(window)
            .size
            .width
            .as_f32();
        let hidden = self.rules_hidden;
        let rules = cx.i18n().text(if hidden {
            Message::BatchShowRules
        } else {
            Message::BatchHideRules
        });
        let (toggle, close) = (cx.entity().downgrade(), cx.entity().downgrade());
        let actions = tool_window::title_button(
            "batch-toggle-rules",
            "icons/panel-left.svg",
            rules,
            true,
            cx,
            move |_, _, cx| {
                let _ = toggle.update(cx, |this, cx| {
                    this.rules_hidden = !this.rules_hidden;
                    cx.notify();
                });
            },
        );
        let header = tool_window::header_with_actions(ICON, title, window, true, cx, actions, {
            move |window, cx| {
                let _ = close.update(cx, |this, cx| this.close(window, cx));
            }
        });
        let mut content = div().flex_1().min_h_0().flex();
        if !hidden {
            content = content
                .child(self.render_rules_panel(window, cx))
                .child(self.render_rules_edge(cx));
        }
        let root = div()
            .id("batch-rename-window")
            .child(tool_window::pointer_drag(
                cx.entity(),
                |this, event, cx| this.drag_moved(event, cx),
                |this, cx| this.drag_ended(cx),
            ))
            .track_focus(&self.focus)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                match event.keystroke.key.as_str() {
                    "tab" if !modifiers.control => {
                        if this.is_correcting(window, cx) {
                            this.correct_next(modifiers.shift, window, cx);
                        } else if modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                    }
                    "escape" if event.is_held => {}
                    "escape" => this.escape(window, cx),
                    "enter" if modifiers.control => this.submit(false, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.active_background)
            .text_color(theme.text)
            .font_family("Inter")
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .text_size(rems(0.8125))
            .line_height(relative(1.25))
            .child(header)
            .child(content.child(self.render_names_panel(cx)))
            .child(self.render_footer(cx));
        let root = self.render_menu(root, window, cx);
        client_decorations::frame(root, theme.border, window, cx)
    }
}
