use super::super::{ContextMenuContent, ContextMenuInstance};
use super::{AdvancedSearchDialog, AdvancedSearchWindow, List};
use crate::components::tooltip::NativeTooltipExt;
use crate::elements::pointer_click::PointerClickExt;
use crate::{
    components::{
        dropdown::{DropdownItem, IconName},
        input::{self, FieldEdge},
        modal::responsive_form_row,
        regex_field::{self, Syntax},
    },
    i18n::{I18nContext, Message},
    theme::ThemeContext,
};
use gpui::prelude::*;
use gpui::*;

fn form_row(
    label: SharedString,
    value: impl IntoElement,
    compact: bool,
    cx: &App,
) -> impl IntoElement {
    responsive_form_row(label, value, rems(6.5), compact, cx)
}

impl AdvancedSearchDialog {
    /// What the help of a field explains; a content search without an expression is plain
    /// text, with nothing to explain.
    pub(super) fn help_syntax(&self, field: usize) -> Option<Syntax> {
        match field {
            0 if self.flags[0] => Some(Syntax::Search),
            0 => Some(Syntax::Wildcards),
            2 if self.flags[1] => Some(Syntax::Search),
            _ => None,
        }
    }
}

impl AdvancedSearchWindow {
    /// Opens a list under its button, or closes it when it is open or was just dismissed
    /// by the press that reaches the button.
    pub(super) fn toggle_list(&mut self, list: List, cx: &mut Context<Self>) {
        let dismissed = self.list_dismissed.take().is_some_and(|(closed, at)| {
            closed == list && at.elapsed() < std::time::Duration::from_millis(300)
        });
        let open = self.shown_list() == Some(list);
        self.context_menus.clear();
        self.list = None;
        cx.notify();
        let Some(bounds) = self.list_anchors.get(&list).copied() else {
            return;
        };
        if dismissed || open {
            return;
        }
        let items = match list {
            List::Unit => self.unit_items(cx),
            List::Help(field) => self.help_items(field, cx),
        };
        let scroll = UniformListScrollHandle::new();
        self.context_menus.push(ContextMenuInstance {
            shortcuts: false,
            native_bounds: None,
            position: crate::components::select_menu::list_origin(bounds),
            content: ContextMenuContent::Items(items),
            scroll_handle: scroll.clone(),
            width: bounds.size.width,
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        self.list = Some((list, scroll));
    }

    /// The list on screen, opened from a button; a text field's menu is none.
    pub(super) fn shown_list(&self) -> Option<List> {
        let (list, scroll) = self.list.as_ref()?;
        let menu = self.context_menus.first()?;
        std::rc::Rc::ptr_eq(&menu.scroll_handle.0, &scroll.0).then_some(*list)
    }

    /// Closes the menus after a press outside, which may be on the button of the list.
    pub(super) fn dismiss_menus(&mut self, cx: &mut Context<Self>) {
        self.list_dismissed = self
            .shown_list()
            .map(|list| (list, std::time::Instant::now()));
        self.list = None;
        self.context_menus.clear();
        cx.notify();
    }

    fn unit_items(&self, cx: &Context<Self>) -> Vec<DropdownItem> {
        let current = self.advanced_search.as_ref().map(|d| d.unit);
        let units = super::render::size_units(cx).into_iter().enumerate();
        let items = units.map(|(index, label)| {
            let h = cx.entity().downgrade();
            let mut item = DropdownItem::new(label, move |_, cx| {
                let _ = h.update(cx, |this, cx| {
                    if let Some(d) = &mut this.advanced_search {
                        d.unit = index;
                    }
                    cx.notify();
                });
            });
            // The chosen unit is checked, as in the other lists.
            if current == Some(index) {
                item.icon = Some(IconName::CheckedChoice);
            }
            item
        });
        items.collect()
    }

    fn help_items(&self, field: usize, cx: &App) -> Vec<DropdownItem> {
        let Some(d) = &self.advanced_search else {
            return Vec::new();
        };
        let syntax = d.help_syntax(field).unwrap_or(Syntax::Search);
        regex_field::help_items(syntax, &d.inputs[field], &self.owner, cx)
    }

    /// Remembers where the button of a list is, over the whole button.
    fn list_anchor(&self, list: List, handle: Entity<Self>) -> impl IntoElement {
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, _, cx| {
                handle.update(cx, |this, _| {
                    this.list_anchors.insert(list, bounds);
                })
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn render_advanced_settings(
        &self,
        mut body: Div,
        handle: Entity<Self>,
        units: [&'static str; 5],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let d = self.advanced_search.as_ref().unwrap();
        let theme = *cx.theme();
        let compact = window.viewport_size().width < rems(30.0).to_pixels(window.rem_size());
        for (index, label, placeholder) in [
            (
                0,
                Message::AdvancedSearchFor,
                Message::AdvancedSearchForPlaceholder,
            ),
            (
                2,
                Message::AdvancedFindText,
                Message::AdvancedFindTextPlaceholder,
            ),
        ] {
            let field = self.advanced_text_field(index, placeholder, handle.clone(), window, cx);
            body = body.child(form_row(cx.i18n().text(label), field, compact, cx));
        }
        body = body.child(form_row(
            "".into(),
            self.advanced_toggles(
                [
                    (4, Message::AdvancedCaseSensitive),
                    (5, Message::AdvancedIgnoreAccents),
                ],
                handle.clone(),
                window,
                cx,
            ),
            compact,
            cx,
        ));
        body = body.child(crate::components::tool_window::section(
            cx.i18n().text(Message::AdvancedSectionLocation),
            Some("icons/folder-open.svg"),
            cx,
        ));
        let folder =
            self.advanced_text_field(1, Message::PathPlaceholder, handle.clone(), window, cx);
        // A folder not found shakes the field, as the path bar does.
        let folder = if d.inputs[1].read(cx).is_invalid() {
            folder
                .with_animation(
                    SharedString::from(format!("advanced-folder-shake-{}", d.folder_shake)),
                    Animation::new(std::time::Duration::from_millis(300)),
                    |field, delta| {
                        let amplitude = (1.0 - delta) * crate::scale::logical(8.0);
                        let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                        field.relative().left(px(offset))
                    },
                )
                .into_any_element()
        } else {
            folder.into_any_element()
        };
        body = body.child(form_row(
            cx.i18n().text(Message::AdvancedSearchIn),
            folder,
            compact,
            cx,
        ));
        body = body.child(form_row(
            "".into(),
            self.advanced_toggles(
                [
                    (2, Message::AdvancedSearchSubfolders),
                    (3, Message::AdvancedSearchInArchives),
                ],
                handle.clone(),
                window,
                cx,
            ),
            compact,
            cx,
        ));
        body = body.child(crate::components::tool_window::section(
            cx.i18n().text(Message::AdvancedSectionFilters),
            Some("icons/funnel.svg"),
            cx,
        ));
        let unit_handle = handle.clone();
        let mut unit = Some(
            crate::components::select_menu::trigger(
                "advanced-unit",
                units[d.unit],
                d.controls[8].is_focused(window),
                true,
                cx,
            )
            .track_focus(&d.controls[8])
            .child(self.list_anchor(List::Unit, handle.clone()))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                unit_handle.update(cx, |this, cx| this.toggle_list(List::Unit, cx));
            }),
        );
        for (start, label) in [(3, Message::AdvancedSize), (5, Message::AdvancedDate)] {
            for (index, placeholder) in [
                (start, Message::AdvancedMin),
                (start + 1, Message::AdvancedMax),
            ] {
                d.inputs[index].update(cx, |input, cx| {
                    input.set_placeholder(
                        if start == 5 {
                            cx.i18n().text(Message::AdvancedDatePlaceholder)
                        } else {
                            cx.i18n().text(placeholder)
                        },
                        cx,
                    )
                });
            }
            let mut fields = div()
                .flex()
                .items_center()
                .gap(rems(0.5))
                .when(compact, |fields| fields.flex_col().items_stretch());
            for index in start..=start + 1 {
                if index != start && !compact {
                    fields = fields.child("–");
                }
                // Short values keep a width fitting them; stacked rows take the full width.
                let mut field = input::field_frame(&d.inputs[index], window, cx)
                    .flex_none()
                    .w(if start == 5 { rems(9.5) } else { rems(5.0) })
                    .when(compact, |field| field.w_full())
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(d.inputs[index].clone()),
                    );
                if start == 5 {
                    let h = handle.clone();
                    field = field.child(
                        input::field_button(
                            SharedString::from(format!("advanced-calendar-{index}")),
                            FieldEdge::Trailing,
                            false,
                            &theme,
                        )
                        .track_focus(&d.controls[if index == 5 { 9 } else { 10 }])
                        .child(input::field_button_icon(
                            "icons/calendar-days.svg",
                            false,
                            &theme,
                        ))
                        // On press, as the unit's list: a second press closes it.
                        .on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                h.update(cx, |this, cx| {
                                    let dismissed = this.calendar_dismissed.take().is_some_and(
                                        |(shown, at)| {
                                            shown == index
                                                && at.elapsed()
                                                    < std::time::Duration::from_millis(300)
                                        },
                                    );
                                    let open = this.advanced_search.as_ref().is_some_and(|d| {
                                        d.calendar.is_some_and(|(shown, _)| shown == index)
                                    });
                                    if open {
                                        if let Some(d) = &mut this.advanced_search {
                                            d.calendar = None;
                                        }
                                    } else if !dismissed {
                                        this.open_calendar(index);
                                    }
                                    cx.notify();
                                });
                            },
                        ),
                    );
                    let measure = handle.clone();
                    // The picker opens under the whole field, as a list under its button.
                    field = field.relative().child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, _, cx| {
                                measure.update(cx, |this, _| {
                                    if let Some(d) = &mut this.advanced_search {
                                        d.calendar_anchors[index - 5] = Some(bounds);
                                    }
                                })
                            },
                        )
                        .absolute()
                        .inset_0(),
                    );
                }
                fields = if compact {
                    fields.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(rems(0.25))
                            .child(div().text_color(theme.text_muted).child(cx.i18n().text(
                                if index == start {
                                    Message::AdvancedMin
                                } else {
                                    Message::AdvancedMax
                                },
                            )))
                            .child(field),
                    )
                } else {
                    fields.child(field)
                };
            }
            if start == 3 {
                fields = fields.child(unit.take().unwrap());
            }
            body = body.child(form_row(cx.i18n().text(label), fields, compact, cx));
        }
        body
    }

    fn advanced_text_field(
        &self,
        index: usize,
        placeholder: Message,
        handle: Entity<Self>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let d = self.advanced_search.as_ref().unwrap();
        let theme = *cx.theme();
        d.inputs[index].update(cx, |input, cx| {
            let placeholder = if index == 0 && d.flags[0] {
                regex_field::EXAMPLE.into()
            } else {
                cx.i18n().text(placeholder)
            };
            input.set_placeholder(placeholder, cx)
        });
        let regex = match index {
            0 => Some(0),
            2 => Some(1),
            _ => None,
        };
        let field = input::field_frame(&d.inputs[index], window, cx);
        let field = match regex {
            Some(flag) => {
                let regex = d.flags[flag];
                let toggle = handle.clone();
                let switch = regex_field::switch(
                    SharedString::from(format!("advanced-flag-{flag}")),
                    regex,
                    cx,
                )
                .track_focus(&d.controls[flag])
                .on_pointer_click(move |_, _, cx| {
                    toggle.update(cx, |this, cx| {
                        if let Some(d) = &mut this.advanced_search {
                            d.flags[flag] = !d.flags[flag];
                        }
                        cx.notify();
                    });
                });
                let help = d.help_syntax(index).map(|syntax| {
                    let id = SharedString::from(format!("advanced-help-{index}"));
                    let list = List::Help(index);
                    regex_field::help_button(id, syntax, self.shown_list() == Some(list), cx)
                        .track_focus(&d.controls[6 + flag])
                        .relative()
                        .child(self.list_anchor(list, handle.clone()))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            handle.update(cx, |this, cx| this.toggle_list(list, cx));
                        })
                });
                return field
                    .child(switch)
                    .child(regex_field::editor(&d.inputs[index], regex))
                    .children(help);
            }
            // The folder is browsed for from the button at its start, as the Space
            // application in the settings.
            None => field.child(
                input::field_option("advanced-choose-folder", FieldEdge::Leading, false, &theme)
                    .track_focus(&d.controls[14])
                    .child(input::field_button_icon(
                        "icons/folder-open.svg",
                        false,
                        &theme,
                    ))
                    .fixed_tooltip(crate::components::tooltip::Tooltip::text(
                        cx.i18n().text(Message::AdvancedChooseFolder),
                    ))
                    .on_click(move |event, window, cx| {
                        handle.update(cx, |this, cx| {
                            // A chosen folder exists: after a click, Enter goes back to the
                            // search rather than to the button, whose Enter asks again.
                            if !event.is_keyboard() {
                                if let Some(d) = &this.advanced_search {
                                    window.focus(&d.focus, cx);
                                }
                            }
                            this.choose_search_folder(window, cx)
                        });
                    }),
            ),
        };
        field.child(regex_field::editor(&d.inputs[index], false))
    }

    fn advanced_toggles(
        &self,
        toggles: [(usize, Message); 2],
        handle: Entity<Self>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut row = div().flex().flex_wrap().gap_x(rems(1.25)).gap_y(rems(0.5));
        for (index, message) in toggles {
            row = row.child(self.advanced_toggle(index, message, handle.clone(), window, cx));
        }
        row
    }

    fn advanced_toggle(
        &self,
        index: usize,
        message: Message,
        handle: Entity<Self>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *cx.theme();
        let checked = self.advanced_search.as_ref().unwrap().flags[index];
        let focus = &self.advanced_search.as_ref().unwrap().controls[index];
        let ring = crate::elements::focus_ring::keyboard_focused(focus, window);
        div()
            .id(SharedString::from(format!("advanced-flag-{index}")))
            .flex()
            .items_center()
            .gap(rems(0.5))
            .track_focus(focus)
            .child(crate::elements::focus_ring::focus_ring(
                crate::elements::checkbox::checkbox(theme, checked, false),
                ring,
                false,
                theme,
            ))
            .child(cx.i18n().text(message))
            .fixed_tooltip(crate::components::tooltip::Tooltip::text(
                cx.i18n().text(message),
            ))
            .on_pointer_click(move |_, _, cx| {
                handle.update(cx, |this, cx| {
                    if let Some(d) = &mut this.advanced_search {
                        d.flags[index] = !d.flags[index];
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }
}
