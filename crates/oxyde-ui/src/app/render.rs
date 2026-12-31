use super::*;

impl Render for OxydeApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reference = crate::scale::normalized_reference(self.config.ui_rem_size);
        crate::scale::set_reference(reference);
        _window.set_rem_size(px(reference as f32));
        self.sync_grid_size();
        let zoom_handle = cx.entity();
        let theme = *cx.theme();
        use crate::components::sidebar::render_sidebar;
        use crate::elements::resize_separator::resize_separator;

        let handle = self.handle.clone().expect("handle set");
        let window_handle = _window.window_handle();
        self.sync_viewers(cx);
        self.release_closed_shell_menu();
        self.prepare_created_item_rename(_window, cx);

        self.window_corners = crate::components::client_decorations::inner_corners(_window);
        let size = crate::components::client_decorations::content_bounds(_window).size;
        if self.network_force_focus_pending {
            self.network_force_focus_pending = false;
            if let Some(confirmation) = &self.network_force_confirmation {
                _window.focus(&confirmation.focus, cx);
            }
        }
        if self.network_focus_restore {
            self.network_focus_restore = false;
            _window.focus(&self.focus_handle, cx);
        }
        if let Some(dialog) = self.network_dialog.as_ref().filter(|dialog| dialog.busy) {
            if !dialog.focus.is_focused(_window) {
                _window.focus(&dialog.focus, cx);
            }
        }
        let win_w = size.width.as_f32();
        let win_h = size.height.as_f32();

        self.list_width = (win_w - self.sidebar_display_width() - logical(1.0)).max(1.0);
        self.list_height = (win_h - crate::components::title_bar::titlebar_h()).max(1.0);
        self.sync_layout_sizes();

        if let Some(DragTarget::SelectionRectangle {
            ref pane_id,
            current_pos,
            ..
        }) = self.drag_target
        {
            let p_id = pane_id.clone();
            let pos = current_pos;
            self.handle_selection_drag(p_id, pos, cx);
        }
        self.shift_delete = _window.modifiers().shift;
        self.measure_metadata_columns(_window, cx);
        self.prepare_results_fields(_window, cx);
        self.prepare_duplicate_tabs(_window, cx);
        self.settle_question(_window, cx);
        self.clamp_scrolls();
        self.follow_active_path(cx);
        self.follow_chooser(cx);
        self.prune_chooser_menus(cx);

        let settings_keyboard = handle.clone();
        let mut root = div()
            .on_key_down(move |event, window, cx| {
                let handled = settings_keyboard.update(cx, |this, cx| {
                    this.region_key(event, window, cx)
                        || this.chooser_key(event, window, cx)
                        || this.handle_file_key(event, window, cx)
                });
                if handled {
                    cx.stop_propagation();
                    return;
                }
                let viewed = settings_keyboard.update(cx, |this, cx| {
                    if this.focus_handle.is_focused(window) && this.space_views(&event.keystroke) {
                        this.view_with_space(window, cx);
                        true
                    } else {
                        false
                    }
                });
                if viewed {
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "escape" {
                    settings_keyboard.update(cx, |this, cx| {
                        if this.pinned_rail_open.is_some() {
                            this.pinned_rail_open = None;
                            cx.stop_propagation();
                            cx.notify();
                        } else if !this.context_menus.is_empty() {
                            this.context_menus.clear();
                            cx.stop_propagation();
                            cx.notify();
                        }
                    });
                }
            })
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().text)
            .font_family("Inter")
            .flex()
            .flex_col()
            .text_size(rems(0.8125))
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        // Low-level capture listeners must be installed during paint.
                        let zoom_handle = zoom_handle.clone();
                        // A tab dragged out through the system (Wayland) and taken by no
                        // window opens in a window of its own.
                        let drag_handle = zoom_handle.clone();
                        window.on_mouse_event(move |event: &FileDropEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            drag_handle.update(cx, |this, cx| match event {
                                FileDropEvent::Cancelled => {
                                    this.detach_cancelled_tab_drag(window, cx)
                                }
                                FileDropEvent::Ended if this.dragging_tab.is_some() => {
                                    this.finish_pointer_drag(cx)
                                }
                                FileDropEvent::Exited => {
                                    this.tab_drag_left_window(cx);
                                    if this.end_program_drag() {
                                        cx.notify();
                                    }
                                }
                                _ => {}
                            });
                        });
                        // Ctrl and the wheel size the grid's cards; Ctrl + and Ctrl - zoom the interface.
                        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && event.modifiers.control
                                && zoom_handle
                                    .update(cx, |this, cx| this.grid_size_wheel(event, window, cx))
                            {
                                cx.stop_propagation();
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_action(cx.listener(Self::on_action_tout_selectionner))
            .on_action(cx.listener(Self::on_action_annuler))
            .on_action(cx.listener(Self::on_action_refaire))
            .on_action(
                cx.listener(|this, _: &Actualiser, window, cx| {
                    this.refresh_active_view(window, cx)
                }),
            )
            .on_action(cx.listener(Self::on_action_copier))
            .on_action(cx.listener(|this, _: &CopierNom, _, cx| this.execute_copy_text(true, cx)))
            .on_action(
                cx.listener(|this, _: &CopierChemin, _, cx| this.execute_copy_text(false, cx)),
            )
            .on_action(cx.listener(Self::on_action_couper))
            .on_action(cx.listener(Self::on_action_coller))
            .on_action(cx.listener(Self::on_action_ouvrir))
            .on_action(cx.listener(Self::on_action_renommer))
            .on_action(cx.listener(Self::on_action_supprimer));

        // Keyboard listeners must share the focused root's dispatch node.
        // A canvas child has its own node and is outside that focus path.
        root = root.on_modifiers_changed({
            let h = handle.clone();
            move |event: &ModifiersChangedEvent, window, cx| {
                h.update(cx, |this, cx| {
                    this.sync_pointer_modifiers(event.modifiers, cx)
                });
                if cx.has_active_drag() {
                    window.refresh();
                }
            }
        });

        root = root
            .on_drag_move::<ExternalPaths>({
                let h = handle.clone();
                move |event, _, cx| {
                    let drag = h.read(cx).external_drag(event.drag(cx));
                    h.update(cx, |app, cx| {
                        app.external_drag_moved(drag, cx);
                        app.external_drop.effect = crate::platform::FileDropEffect::None;
                        app.external_drop.submitted = false;
                        app.sync_pointer_modifiers(event.event.modifiers, cx);
                    })
                }
            })
            .on_drag_move::<FileDragData>({
                let h = handle.clone();
                move |event, _, cx| {
                    let data = event.drag(cx);
                    let (paths, trashed) = (data.paths.clone(), data.from_trash);
                    h.update(cx, |this, cx| {
                        this.set_file_drag_new_tab(false, cx);
                        this.drag_moved(&paths, false, trashed, cx);
                    })
                }
            })
            .child(
                canvas(|bounds, _, _| bounds, {
                    let h = handle.clone();
                    move |_, _, window, _| {
                        let cancel_handle = h.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                cancel_handle.update(cx, |this, _| {
                                    this.suppress_item_selection_click = false;
                                    this.item_label_press = false;
                                });
                            }
                            // The other button cancels a file drag, as in Explorer.
                            if phase == DispatchPhase::Capture
                                && cancel_handle.update(cx, |this, cx| {
                                    let other = if this.drag_secondary {
                                        MouseButton::Left
                                    } else {
                                        MouseButton::Right
                                    };
                                    this.secondary_press = event.button == MouseButton::Right;
                                    event.button == other && this.cancel_file_drag(window, cx)
                                })
                            {
                                cx.stop_propagation();
                            }
                        });
                        let release_handle = h.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                release_handle
                                    .update(cx, |this, _| this.last_release = event.position);
                            }
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left
                            {
                                release_handle.update(cx, |this, cx| {
                                    // Apply the release's modifiers before any drop handler executes.
                                    this.sync_pointer_modifiers(event.modifiers, cx);
                                    if this.item_selection_drag {
                                        // Let GPUI observe the release and clear its pending press.
                                        // Suppress only the resulting item click, not event propagation.
                                        if let Some(DragTarget::SelectionRectangle {
                                            pane_id,
                                            ..
                                        }) = &this.drag_target
                                        {
                                            this.handle_selection_drag(
                                                pane_id.clone(),
                                                event.position,
                                                cx,
                                            );
                                        }
                                        this.finish_pointer_drag(cx);
                                        this.suppress_item_selection_click = true;
                                    } else {
                                        this.item_press = None;
                                    }
                                });
                            }
                        });
                        let move_handle = h.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let event_position = event.position;
                                let over = move_handle.update(cx, |this, cx| {
                                    this.handle_pointer_move(event, window, cx);
                                    this.track_tab_drag(event.position, window, cx)
                                });
                                // A tab dragged over another main window: its zones follow
                                // the pointer as if the drag were its own.
                                if let Some((other, position)) = over {
                                    let event = MouseMoveEvent {
                                        position,
                                        ..event.clone()
                                    };
                                    let _ = other.update(cx, |_, other, cx| {
                                        other.dispatch_event(event.to_platform_input(), cx)
                                    });
                                    // In front of this one, it hides the zones here.
                                    if within(window, event_position) {
                                        cx.stop_propagation();
                                    }
                                }
                            }
                        });
                        // Released over another main window in front of this one, inside
                        // it: the window's own release, outside it, does not see it.
                        let h = h.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture
                                || event.button != MouseButton::Left
                                || !within(window, event.position)
                            {
                                return;
                            }
                            let over = h.update(cx, |this, cx| {
                                this.track_tab_drag(event.position, window, cx)
                            });
                            let Some((other, position)) = over else {
                                return;
                            };
                            let release = MouseUpEvent {
                                position,
                                ..event.clone()
                            };
                            let _ = other.update(cx, |_, other, cx| {
                                other.dispatch_event(release.to_platform_input(), cx)
                            });
                            h.update(cx, |this, cx| {
                                this.drop_dragged_tab_outside(event.position, window, cx);
                                this.finish_pointer_drag(cx)
                            });
                            cx.stop_propagation();
                        });
                    }
                })
                .absolute()
                .size_full(),
            )
            // A menu's thumb dragged over this window: nothing here reacts to the pointer.
            .when(self.popup_scroll_dragging(), |root| {
                root.child(
                    deferred(
                        canvas(
                            |_, window, _| {
                                window.insert_hitbox(
                                    Bounds::new(Point::default(), window.viewport_size()),
                                    HitboxBehavior::BlockMouse,
                                )
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_0(),
                    )
                    .with_priority(100),
                )
            })
            .on_mouse_up_out(MouseButton::Left, {
                let h = handle.clone();
                move |event, window, cx| {
                    let outside = !Bounds::new(Point::default(), window.viewport_size())
                        .contains(&event.position);
                    // Released over another main window, a dragged tab drops in the zone
                    // under the pointer there, before anything else sees the release.
                    let over = outside
                        .then(|| {
                            h.update(cx, |this, cx| {
                                this.track_tab_drag(event.position, window, cx)
                            })
                        })
                        .flatten();
                    if let Some((other, position)) = over {
                        let event = MouseUpEvent {
                            position,
                            ..event.clone()
                        };
                        let _ = other.update(cx, |_, other, cx| {
                            other.dispatch_event(event.to_platform_input(), cx)
                        });
                    }
                    h.update(cx, |this, cx| {
                        // Released outside the window: a dragged tab leaves it.
                        if outside {
                            this.drop_dragged_tab_outside(event.position, window, cx);
                        }
                        this.finish_pointer_drag(cx)
                    })
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let h = handle.clone();
                move |_, _window, cx| {
                    h.update(cx, |this, cx| {
                        this.adopt_stray_dragged_tab(cx);
                        this.finish_pointer_drag(cx);
                    });
                }
            })
            .when(SECONDARY_DRAG, |root| {
                let finish = |h: Entity<Self>| {
                    move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
                        h.update(cx, |this, cx| {
                            if this.drag_secondary {
                                this.finish_pointer_drag(cx);
                            }
                        })
                    }
                };
                root.on_mouse_up(MouseButton::Right, finish(handle.clone()))
                    .on_mouse_up_out(MouseButton::Right, finish(handle.clone()))
            })
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), {
                let h = handle.clone();
                move |_, _, cx| {
                    h.update(cx, |v, cx| {
                        let p_id = v.state.active_pane_id.clone();
                        v.go_back(&p_id, cx)
                    });
                }
            })
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), {
                let h = handle.clone();
                move |_, _, cx| {
                    h.update(cx, |v, cx| {
                        let p_id = v.state.active_pane_id.clone();
                        v.go_forward(&p_id, cx)
                    });
                }
            })
            .child({
                // ── Custom title bar, or a file chooser's header ─────────
                use crate::components::title_bar::render_title_bar;
                match self.render_chooser_header(_window, cx) {
                    Some(header) => header,
                    None => render_title_bar(self, handle.clone(), _window, cx).into_any_element(),
                }
            })
            .child({
                // ── Horizontal content area (sidebar + panes) ─────────────
                let layout_tree = &self.state.layout;
                div()
                    .flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child({
                        let handle = handle.clone();
                        self.section(
                            "sidebar",
                            div()
                                .w(px(self.sidebar_display_width()))
                                .h_full()
                                .flex_none(),
                            _window,
                            cx,
                            move |this, window, cx| {
                                render_sidebar(this, handle.clone(), window, cx).into_any_element()
                            },
                        )
                    })
                    .child(
                        resize_separator("sidebar-resize", Axis::Horizontal)
                            .dragging(matches!(self.drag_target, Some(DragTarget::SidebarResize)))
                            .on_press({
                                let h = handle.clone();
                                move |e, _, cx| {
                                    h.update(cx, |this, cx| {
                                        if e.click_count == 2 {
                                            this.fit_sidebar();
                                        }
                                        this.drag_target = Some(DragTarget::SidebarResize);
                                        this.grab_offset =
                                            e.position.x.as_f32() - this.sidebar_display_width();
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            // One actions bar over every pane, for the active one.
                            .when(self.action_bar_shown(), |panes| {
                                let handle = handle.clone();
                                panes.child(self.section(
                                    "action-bar",
                                    div().w_full().flex_none().h(px(self.action_bar_height())),
                                    _window,
                                    cx,
                                    move |this, _, cx| {
                                        this.prepare_action_bar(cx);
                                        crate::components::action_bar::render_action_bar(
                                            this,
                                            handle.clone(),
                                            cx,
                                        )
                                    },
                                ))
                            })
                            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(
                                self.render_layout_node(layout_tree, handle.clone(), _window, cx),
                            )),
                    )
                    // Anything pressed among a chooser's folders and entries is looking around.
                    .when(self.chooser.is_some(), |content| {
                        let h = handle.clone();
                        content.capture_any_mouse_down(move |_, _, cx| {
                            h.update(cx, |this, cx| this.chooser_pressed(cx))
                        })
                    })
            })
            // ── A file chooser's form, below the entries ─────────────────
            .when_some(self.chooser_form(), |root, form| root.child(form));

        root = self.render_context_menus(root, handle.clone(), window_handle, win_h, _window, cx);

        // Closed, it still prepares the menu's window.
        root = root.child(crate::components::sidebar::render_pinned_menu(
            self,
            handle.clone(),
            _window,
            cx,
        ));

        self.ensure_dialog_window(dialog_windows::DialogKind::Trash, _window, cx);
        self.ensure_dialog_window(dialog_windows::DialogKind::Conflict, _window, cx);
        self.ensure_dialog_window(dialog_windows::DialogKind::FailedItem, _window, cx);
        // Modal prompts are fixed native windows centered over this one.
        for kind in dialog_windows::DialogKind::FIXED {
            self.ensure_dialog_window(kind, _window, cx);
        }

        root = root.child(deferred(self.render_toasts(_window, cx)));
        // After the lists, whose listeners it must follow.
        root = root.child(crate::app::drag::programs::release_guard(handle.clone()));
        crate::components::client_decorations::frame(root, theme.border, _window, cx)
    }
}

/// Whether `position` falls in `window`'s own area.
fn within(window: &Window, position: Point<Pixels>) -> bool {
    Bounds::new(Point::default(), window.viewport_size()).contains(&position)
}
