use super::ThemeContext;
use crate::ui::app::FileDropTargetExt;
use crate::ui::app::{FileDragData, OxydeApp};
use crate::ui::components::tabs::{Tab, TabBar, TabDragPreview, TabPosition};
use crate::ui::elements::motion;
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use gpui::prelude::*;
use gpui::*;

fn update_tab_drop_target(
    drop_target_pane: &mut Option<String>,
    drop_target_idx: &mut Option<usize>,
    source_pane: &str,
    source_index: usize,
    target_pane: &str,
    target_index: usize,
) -> bool {
    // Either side of the source tab leaves it in place: the target is its own slot,
    // which keeps the room it left open while the pointer stays over its strip.
    let is_noop = source_pane == target_pane
        && (source_index == target_index || source_index.checked_add(1) == Some(target_index));
    let next_index = Some(if is_noop { source_index } else { target_index });
    let next_pane = Some(target_pane);
    let changed = *drop_target_idx != next_index || drop_target_pane.as_deref() != next_pane;
    *drop_target_idx = next_index;
    if drop_target_pane.as_deref() != next_pane {
        *drop_target_pane = next_pane.map(str::to_owned);
    }
    changed
}

/// How far tab `index` of `pane` moves aside while a tab is dragged, so the others
/// open the slot it would land in: within its own strip they close the place it left
/// and open the target; another strip only opens the target, and the source closes
/// its hole once the tab targets elsewhere or leaves every strip.
fn tab_shift(
    pane: &str,
    index: usize,
    source: (&str, usize),
    target: Option<(&str, usize)>,
    width: f32,
) -> f32 {
    let (source_pane, source_index) = source;
    match target {
        Some((target_pane, target_index)) if target_pane == pane => {
            if source_pane != pane {
                if index >= target_index {
                    width
                } else {
                    0.0
                }
            } else if target_index > source_index && index > source_index && index < target_index {
                -width
            } else if target_index < source_index && index >= target_index && index < source_index {
                width
            } else {
                0.0
            }
        }
        _ if source_pane == pane && index > source_index => -width,
        _ => 0.0,
    }
}

fn tab_drop_zone_contains_pointer(
    bounds: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    position: Point<Pixels>,
) -> bool {
    bounds.contains(&position) && viewport.contains(&position)
}

impl OxydeApp {
    fn tab_drive_name(&self, path: &str, cx: &Context<Self>) -> Option<String> {
        let norm_tab = path.trim_end_matches(std::path::is_separator);
        // The sidebar's drives are these, in this order, without its unfolded folders.
        let drive = self.places.drives.iter().find(|drive| {
            let norm_drive = drive.path.trim_end_matches(std::path::is_separator);
            if cfg!(target_os = "windows") {
                norm_drive.eq_ignore_ascii_case(norm_tab)
            } else {
                norm_drive == norm_tab
            }
        })?;
        let norm_drive = drive.path.trim_end_matches(std::path::is_separator);
        Some(if !cfg!(target_os = "windows") {
            // Linux names a volume alone, as the sidebar.
            crate::ui::format::drive_name(drive, cx.i18n())
        } else if drive.label.is_empty() {
            let mut args = FluentArgs::new();
            args.set("drive", norm_drive);
            cx.i18n()
                .text_with_args(Message::LocalDrive, &args)
                .to_string()
        } else {
            format!("{} ({})", drive.label, norm_drive)
        })
    }

    pub(super) fn render_pane_tabs(
        &self,
        pane: &crate::ui::workspace::PaneState,
        handle: Entity<Self>,
        cx: &mut Context<Self>,
    ) -> Div {
        let h = handle.clone();
        let p_id = pane.id.clone();
        let theme = *cx.theme();

        let active_idx = pane.active_tab_index;
        let tabs_count = pane.tabs.len();
        // A window's last tab closes it while another main window stays.
        let can_close_tab =
            self.state.can_close_tabs_of(&pane.id) || self.browsing_window_count() > 1;
        let can_reopen_closed_tab = !self.state.closed_tabs.is_empty();
        // The dragged tab, the slot it targets and the room it takes.
        let dragged = self.dragging_tab.clone();
        let target = self.drop_target_pane.clone().zip(self.drop_target_idx);
        // It may come from another main window.
        let dragged_width = dragged
            .as_ref()
            .and_then(|(pane, index)| {
                self.workspaces()
                    .find_map(|workspace| workspace.layout.find_pane(pane))?
                    .tab_strip
                    .tab_widths
                    .borrow()
                    .get(*index)
                    .copied()
            })
            .unwrap_or(0.0);
        let new_tab_shift = dragged.as_ref().map_or(0.0, |(pane, index)| {
            tab_shift(
                &p_id,
                tabs_count,
                (pane, *index),
                target.as_ref().map(|(pane, index)| (pane.as_str(), *index)),
                dragged_width,
            )
        });
        let mut tab_bar = TabBar::new(SharedString::from(format!("tab-bar-{}", p_id)))
            .scroll_state(
                pane.tab_strip.clone(),
                pane.active_tab().id.clone(),
                active_idx,
            )
            .new_tab_shift(new_tab_shift)
            .hold_overflow(dragged.is_some())
            // A tool's bar offers neither a new tab nor a menu.
            .when(!pane.active_tab().is_tool(), |bar| {
                bar.on_new_tab({
                    let h = h.clone();
                    let p_id_cap = p_id.clone();
                    move |_, cx| h.update(cx, |this, cx| this.add_home_tab(&p_id_cap, cx))
                })
                .on_blank_right_click({
                    let h = h.clone();
                    let p_id_cap = p_id.clone();
                    move |position, _, cx| {
                        h.update(cx, |this, cx| {
                            use crate::ui::app::{ContextMenuContent, ContextMenuInstance};
                            this.context_menus.clear();
                            this.context_menus.push(ContextMenuInstance {
                                shortcuts: false,
                                native_bounds: None,
                                position,
                                content: ContextMenuContent::Items(
                                    crate::ui::components::tab_bar_context_menu_items(
                                        cx.i18n(),
                                        h.clone(),
                                        p_id_cap.clone(),
                                        !this.state.closed_tabs.is_empty(),
                                    ),
                                ),
                                scroll_handle: gpui::UniformListScrollHandle::new(),
                                width: px(0.0),
                                open_left: false,
                                hovered_item: None,
                                native_request_id: None,
                                open_up: false,
                            });
                            cx.notify();
                        });
                    }
                })
            });

        for (t_ix, tab_data) in pane.tabs.iter().enumerate() {
            let is_tab_active = t_ix == active_idx;
            let h = h.clone();

            let is_root = tab_data.path.len() <= 3 && tab_data.path.chars().nth(1) == Some(':');
            let is_virtual = tab_data.is_tool()
                || matches!(tab_data.path.as_str(), "__network_vincinity__" | "trash://")
                || crate::ui::app::search::search_label(&tab_data.path, cx.i18n()).is_some();
            // Linux names a mount point as its volume in the sidebar, `/` included.
            let drive_name = (is_root || !cfg!(target_os = "windows"))
                .then(|| self.tab_drive_name(&tab_data.path, cx))
                .flatten();
            let label = if tab_data.is_viewer() {
                cx.i18n().text(Message::ViewerTitle).to_string()
            } else if tab_data.is_settings() {
                cx.i18n().text(Message::SettingsTitle).to_string()
            } else if let Some(label) =
                crate::ui::app::search::search_label(&tab_data.path, cx.i18n())
            {
                label
            } else if tab_data.path == "__network_vincinity__" {
                cx.i18n().text(Message::SidebarNetwork).to_string()
            } else if tab_data.path == "trash://" {
                cx.i18n().text(Message::SidebarTrash).to_string()
            } else if tab_data.path == oxyde_lib::platform::WSL_ROOT {
                cx.i18n().text(Message::SidebarLinux).to_string()
            } else if let Some(name) = drive_name {
                name
            } else if is_root {
                tab_data
                    .path
                    .trim_end_matches(std::path::is_separator)
                    .to_string()
            } else {
                tab_data
                    .path
                    .split(std::path::is_separator)
                    .rfind(|p| !p.is_empty())
                    .map(oxyde_lib::utils::path_text::display)
                    .unwrap_or_else(|| cx.i18n().text(Message::UnknownItem).to_string())
            };

            let position = if t_ix == 0 {
                TabPosition::First
            } else if t_ix == tabs_count - 1 {
                TabPosition::Last
            } else {
                TabPosition::Middle
            };

            let label_cap = label.clone();
            let tab_path = tab_data.path.clone();
            let is_dragging = self.dragging_tab == Some((p_id.clone(), t_ix));
            let context_anchor_key = format!("tab-{}-{}", p_id, t_ix);

            use crate::ui::components::tabs::TabIcon;
            let tab_icon =
                match tab_data.path.as_str() {
                    "viewer://" => TabIcon::Svg("icons/eye.svg"),
                    "settings://" => TabIcon::Svg("icons/settings.svg"),
                    "__network_vincinity__" => TabIcon::Svg("icons/globe.svg"),
                    "trash://" => TabIcon::Svg("icons/trash-sidebar.svg"),
                    oxyde_lib::platform::WSL_ROOT => TabIcon::Svg("icons/box.svg"),
                    _ => {
                        if let Some(drive) = self.places.drives.iter().find(|drive| {
                            crate::ui::paths::paths_match(&drive.path, &tab_data.path)
                        }) {
                            TabIcon::Svg(crate::ui::components::icons::drive_icon_path(drive))
                        } else {
                            TabIcon::Item {
                                path: tab_data.path.clone(),
                                icon: crate::ui::components::icons::get_icon_type(
                                    &label,
                                    true,
                                    Some(&tab_data.path),
                                    false,
                                    false,
                                ),
                                system: cfg!(target_os = "windows") && self.use_system_icons(),
                            }
                        }
                    }
                };
            let tab = Tab::new(
                SharedString::from(format!("tab-{}-{}", p_id, t_ix)),
                label.clone(),
            )
            .selected(is_tab_active)
            .opened_at(tab_data.opened_at)
            // Internal locations show their translated name, never their technical path.
            .when(self.context_menus.is_empty(), |tab| {
                tab.tooltip_path(if is_virtual {
                    label.clone()
                } else {
                    tab_data.path.clone()
                })
            })
            .position(position)
            .icon(tab_icon.clone())
            .on_click({
                let h = h.clone();
                let p_id_cap = p_id.clone();
                move |_, cx| {
                    h.update(cx, |this, cx| this.switch_tab(&p_id_cap, t_ix, cx));
                }
            })
            .on_bounds({
                let h = h.clone();
                let anchor_key = context_anchor_key.clone();
                move |bounds, cx| {
                    let anchor = point(bounds.left(), bounds.bottom());
                    h.update(cx, |this, _| {
                        // Called at each frame: the key is copied only when the tab moved.
                        if this.context_anchor_points.get(&anchor_key) != Some(&anchor) {
                            this.context_anchor_points
                                .insert(anchor_key.clone(), anchor);
                        }
                    });
                }
            })
            // A tool's tab has no tab-level actions worth a menu.
            .when(!tab_data.is_tool(), |tab| {
                tab.on_right_click({
                    let h = h.clone();
                    let p_id_cap = p_id.clone();
                    let anchor_key = context_anchor_key.clone();
                    move |_, cx, pos| {
                        h.update(cx, |this, cx| {
                            use crate::ui::app::{ContextMenuContent, ContextMenuInstance};
                            let position = this
                                .context_anchor_points
                                .get(&anchor_key)
                                .copied()
                                .unwrap_or(pos);
                            this.context_menus.clear();
                            let can_move_to_new_window =
                                this.can_move_tab_to_new_window(&p_id_cap, t_ix);
                            let has_duplicate_tabs =
                                !this.state.duplicate_tabs(&p_id_cap, t_ix).is_empty();
                            this.context_menus.push(ContextMenuInstance {
                                shortcuts: false,
                                native_bounds: None,
                                position,
                                content: ContextMenuContent::Items(
                                    crate::ui::components::tab_context_menu_items(
                                        cx.i18n(),
                                        h.clone(),
                                        p_id_cap.clone(),
                                        t_ix,
                                        tabs_count,
                                        has_duplicate_tabs,
                                        can_close_tab,
                                        can_reopen_closed_tab,
                                        can_move_to_new_window,
                                    ),
                                ),
                                scroll_handle: gpui::UniformListScrollHandle::new(),
                                width: px(0.0),
                                open_left: false,
                                hovered_item: None,
                                native_request_id: None,
                                open_up: false,
                            });
                            cx.notify();
                        });
                    }
                })
            })
            .when(can_close_tab, |tab| {
                tab.on_middle_click({
                    let h = h.clone();
                    let p_id_cap = p_id.clone();
                    move |_, cx| {
                        h.update(cx, |this, cx| this.close_tab(&p_id_cap, t_ix, cx));
                    }
                })
            })
            .when(can_close_tab, |s| {
                let h = h.clone();
                let p_id_cap = p_id.clone();
                s.on_close(move |_, cx| {
                    h.update(cx, |this, cx| this.close_tab(&p_id_cap, t_ix, cx));
                })
            })
            .on_drag((p_id.clone(), t_ix), {
                let lbl = label_cap.clone();
                let h = h.clone();
                let p_id_cap = p_id.clone();
                move |_grip, _window, cx| {
                    let width = h.update(cx, |this, _| {
                        this.dragging_tab = Some((p_id_cap.clone(), t_ix));
                        // Lifted over its own slot: its room stays open.
                        this.drop_target_pane = Some(p_id_cap.clone());
                        this.drop_target_idx = Some(t_ix);
                        this.state
                            .layout
                            .find_pane(&p_id_cap)
                            .and_then(|pane| pane.tab_strip.tab_widths.borrow().get(t_ix).copied())
                    });
                    let preview = TabDragPreview {
                        label: lbl.clone(),
                        icon: tab_icon.clone(),
                        width: width.map(px),
                    };
                    // Shown in a window of its own, which follows it out of this one.
                    #[cfg(target_os = "windows")]
                    h.update(cx, |this, cx| {
                        this.tab_drag_ghost = Some((preview.clone(), _grip));
                        this.prepare_tab_ghost(_window, cx);
                    });
                    let preview = cx.new(|_| preview);
                    // Outside the windows, the compositor shows it as the drag's icon.
                    #[cfg(not(target_os = "windows"))]
                    if crate::ui::components::popup::available() {
                        let detaches = h.read(cx).state.can_detach_tab(&p_id_cap, t_ix);
                        crate::ui::app::drag::wayland_tab_icon(
                            &preview,
                            _grip,
                            detaches,
                            h.downgrade(),
                            _window,
                            cx,
                        );
                    }
                    preview
                }
            })
            .with_dragging(is_dragging);
            let shift = dragged.as_ref().map_or(0.0, |(pane, index)| {
                tab_shift(
                    &p_id,
                    t_ix,
                    (pane, *index),
                    target.as_ref().map(|(pane, index)| (pane.as_str(), *index)),
                    dragged_width,
                )
            });
            // Keyed by position too: after a drop, a tab at a new index starts settled
            // instead of gliding back from the offset its layout now includes.
            let tab = div().relative().w_full().child(tab).with_spring(
                SharedString::from(format!("tab-shift-{}-{t_ix}", tab_data.id)),
                motion::glide(shift),
                |tab, x| tab.left(px(x)),
            );

            tab_bar = tab_bar.child(
                div()
                    .relative()
                    .max_w(crate::ui::style::TAB_MAX_WIDTH)
                    .min_w(crate::ui::style::TAB_MIN_WIDTH)
                    .flex_basis(crate::ui::style::TAB_MAX_WIDTH)
                    .flex_shrink(1.0)
                    .child(tab)
                    // File Drop Zone (drop files onto tab to move them to that tab's directory)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .external_file_drop(h.clone(), tab_path.clone())
                            .on_drag_move::<ExternalPaths>({
                                let h = h.clone();
                                let pane_id = p_id.clone();
                                move |event, _, cx| {
                                    h.update(cx, |app, cx| {
                                        if app.state.find_pane(&pane_id).is_some_and(|pane| {
                                            tab_drop_zone_contains_pointer(
                                                event.bounds,
                                                pane.tab_strip.scroll.bounds(),
                                                event.event.position,
                                            )
                                        }) {
                                            app.hover_tab_during_drag(&pane_id, t_ix, cx);
                                        } else {
                                            app.leave_tab_during_drag(&pane_id, t_ix);
                                        }
                                    });
                                }
                            })
                            .on_drag_move::<FileDragData>({
                                let h = h.clone();
                                let pane_id = p_id.clone();
                                move |event, _, cx| {
                                    h.update(cx, |this, cx| {
                                        if this.state.find_pane(&pane_id).is_some_and(|pane| {
                                            tab_drop_zone_contains_pointer(
                                                event.bounds,
                                                pane.tab_strip.scroll.bounds(),
                                                event.event.position,
                                            )
                                        }) {
                                            this.set_file_drag_new_tab(false, cx);
                                            this.hover_tab_during_drag(&pane_id, t_ix, cx);
                                        } else {
                                            this.leave_tab_during_drag(&pane_id, t_ix);
                                        }
                                    });
                                }
                            })
                            .drag_over::<FileDragData>({
                                let h_over = h.clone();
                                let tgt = tab_path.clone();
                                move |style, data, _, cx| {
                                    if h_over.update(cx, |this, cx| {
                                        this.note_drag_target(&data.paths, &tgt, cx)
                                    }) {
                                        return style;
                                    }
                                    style.bg(theme.selection_hover)
                                }
                            })
                            .on_drop({
                                let h = h.clone();
                                let target = tab_path.clone();
                                move |data: &FileDragData, _, cx| {
                                    if crate::ui::workspace::is_tool_path(&target) {
                                        return;
                                    }
                                    let paths = data.paths.clone();
                                    h.update(cx, |this, cx| {
                                        this.execute_file_drop(paths.to_vec(), target.clone(), cx);
                                    });
                                }
                            }),
                    )
                    // Left Drop Zone
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w_1_2()
                            .on_drag_move::<(String, usize)>({
                                let h = h.clone();
                                let p_id_cap = p_id.clone();
                                move |event, _, app| {
                                    let (source_pane, source_index) = event.drag(app).clone();
                                    h.update(app, |v, cx| {
                                        let Some(pane) = v.state.layout.find_pane(&p_id_cap) else {
                                            return;
                                        };
                                        if !tab_drop_zone_contains_pointer(
                                            event.bounds,
                                            pane.tab_strip.scroll.bounds(),
                                            event.event.position,
                                        ) {
                                            return;
                                        }
                                        if !v.can_take_dragged_tab(
                                            &source_pane,
                                            source_index,
                                            &p_id_cap,
                                        ) {
                                            return;
                                        }
                                        let changed = update_tab_drop_target(
                                            &mut v.drop_target_pane,
                                            &mut v.drop_target_idx,
                                            &source_pane,
                                            source_index,
                                            &p_id_cap,
                                            t_ix,
                                        );
                                        let had_split_highlight =
                                            v.highlight_split_pane.take().is_some();
                                        if changed || had_split_highlight {
                                            cx.notify();
                                        }
                                    });
                                }
                            })
                            .on_drop({
                                let h = h.clone();
                                let p_id_cap = p_id.clone();
                                move |(from_p, from_t): &(String, usize), _, app| {
                                    let (f_p, f_t) = (from_p.clone(), *from_t);
                                    h.update(app, |this, cx| {
                                        let Some((f_p, f_t)) =
                                            this.adopt_dropped_tab(&f_p, f_t, &p_id_cap, cx)
                                        else {
                                            return;
                                        };
                                        if !this.state.can_merge_tab(&f_p, f_t, &p_id_cap) {
                                            return;
                                        }
                                        if f_p == p_id_cap {
                                            this.state.reorder_tabs_id(&p_id_cap, f_t, t_ix);
                                        } else {
                                            this.state.move_tab_to_pane_id(&f_p, f_t, &p_id_cap);
                                            if let Some(pane) =
                                                this.state.layout.find_pane(&p_id_cap)
                                            {
                                                this.state.reorder_tabs_id(
                                                    &p_id_cap,
                                                    pane.tabs.len() - 1,
                                                    t_ix,
                                                );
                                            }
                                        }
                                        this.drop_target_idx = None;
                                        this.drop_target_pane = None;
                                        this.dragging_tab = None;
                                        this.reconcile_watchers(cx);
                                        this.save_workspace(cx);
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    // Right Drop Zone
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .h_full()
                            .w_1_2()
                            .on_drag_move::<(String, usize)>({
                                let h = h.clone();
                                let p_id_cap = p_id.clone();
                                move |event, _, app| {
                                    let (source_pane, source_index) = event.drag(app).clone();
                                    h.update(app, |v, cx| {
                                        let Some(pane) = v.state.layout.find_pane(&p_id_cap) else {
                                            return;
                                        };
                                        if !tab_drop_zone_contains_pointer(
                                            event.bounds,
                                            pane.tab_strip.scroll.bounds(),
                                            event.event.position,
                                        ) {
                                            return;
                                        }
                                        if !v.can_take_dragged_tab(
                                            &source_pane,
                                            source_index,
                                            &p_id_cap,
                                        ) {
                                            return;
                                        }
                                        let changed = update_tab_drop_target(
                                            &mut v.drop_target_pane,
                                            &mut v.drop_target_idx,
                                            &source_pane,
                                            source_index,
                                            &p_id_cap,
                                            t_ix + 1,
                                        );
                                        let had_split_highlight =
                                            v.highlight_split_pane.take().is_some();
                                        if changed || had_split_highlight {
                                            cx.notify();
                                        }
                                    });
                                }
                            })
                            .on_drop({
                                let h = h.clone();
                                let p_id_cap = p_id.clone();
                                move |(from_p, from_t): &(String, usize), _, app| {
                                    let (f_p, f_t) = (from_p.clone(), *from_t);
                                    h.update(app, |this, cx| {
                                        let Some((f_p, f_t)) =
                                            this.adopt_dropped_tab(&f_p, f_t, &p_id_cap, cx)
                                        else {
                                            return;
                                        };
                                        if !this.state.can_merge_tab(&f_p, f_t, &p_id_cap) {
                                            return;
                                        }
                                        if f_p == p_id_cap {
                                            this.state.reorder_tabs_id(&p_id_cap, f_t, t_ix + 1);
                                        } else {
                                            this.state.move_tab_to_pane_id(&f_p, f_t, &p_id_cap);
                                            if let Some(pane) =
                                                this.state.layout.find_pane(&p_id_cap)
                                            {
                                                this.state.reorder_tabs_id(
                                                    &p_id_cap,
                                                    pane.tabs.len() - 1,
                                                    t_ix + 1,
                                                );
                                            }
                                        }
                                        this.drop_target_idx = None;
                                        this.drop_target_pane = None;
                                        this.dragging_tab = None;
                                        this.reconcile_watchers(cx);
                                        this.save_workspace(cx);
                                        cx.notify();
                                    });
                                }
                            }),
                    )
                    .child(width_probe(&pane.tab_strip, t_ix)),
            );
        }

        div()
            .h(crate::ui::style::TAB_BAR_HEIGHT)
            .w_full()
            .relative()
            .external_tab_drop(h.clone(), p_id.clone())
            .on_drag_move::<FileDragData>({
                let h = h.clone();
                let strip_pane = p_id.clone();
                move |event, window, cx| {
                    let strip = h
                        .read(cx)
                        .state
                        .layout
                        .find_pane(&strip_pane)
                        .map(|pane| pane.tab_strip.clone());
                    if event.bounds.contains(&event.event.position) {
                        if let Some(strip) = &strip {
                            crate::ui::components::tabs::scroll::drag_scroll(
                                strip,
                                event.event.position.x,
                                window,
                            );
                        }
                        h.update(cx, |this, cx| {
                            let value = !this.tab_drop_directories(event.drag(cx)).is_empty();
                            this.set_file_drag_new_tab(value, cx);
                        });
                    } else if let Some(strip) = &strip {
                        crate::ui::components::tabs::scroll::stop_drag_scroll(strip);
                    }
                }
            })
            .on_drag_move::<(String, usize)>({
                let h = h.clone();
                let p_id_cap = p_id.clone();
                move |event, window, app| {
                    if let Some(strip) = h
                        .read(app)
                        .state
                        .layout
                        .find_pane(&p_id_cap)
                        .map(|pane| pane.tab_strip.clone())
                    {
                        if event.bounds.contains(&event.event.position) {
                            crate::ui::components::tabs::scroll::drag_scroll(
                                &strip,
                                event.event.position.x,
                                window,
                            );
                        } else {
                            crate::ui::components::tabs::scroll::stop_drag_scroll(&strip);
                        }
                    }
                    if !event.bounds.contains(&event.event.position) {
                        // Leaving the strip gives its room back.
                        h.update(app, |v, cx| {
                            if v.drop_target_pane.as_deref() == Some(p_id_cap.as_str()) {
                                v.drop_target_pane = None;
                                v.drop_target_idx = None;
                                cx.notify();
                            }
                        });
                        return;
                    }
                    let (source_pane, source_index) = event.drag(app).clone();
                    h.update(app, |v, cx| {
                        if let Some(pane) = v.state.layout.find_pane(&p_id_cap) {
                            if !v.can_take_dragged_tab(&source_pane, source_index, &p_id_cap) {
                                return;
                            }
                            // Capture dispatch visits this wrapper before the tab halves.
                            // Free space and the + button therefore fall back to the end.
                            let changed = update_tab_drop_target(
                                &mut v.drop_target_pane,
                                &mut v.drop_target_idx,
                                &source_pane,
                                source_index,
                                &p_id_cap,
                                pane.tabs.len(),
                            );
                            let had_split_highlight = v.highlight_split_pane.take().is_some();
                            if changed || had_split_highlight {
                                cx.notify();
                            }
                        }
                    });
                }
            })
            .on_drop({
                let h = h.clone();
                let p_id_cap = p_id.clone();
                move |(from_p, f_t): &(String, usize), _, app| {
                    let (f_p, f_t) = (from_p.clone(), *f_t);
                    h.update(app, |this, cx| {
                        let Some((f_p, f_t)) = this.adopt_dropped_tab(&f_p, f_t, &p_id_cap, cx)
                        else {
                            return;
                        };
                        if !this.state.can_merge_tab(&f_p, f_t, &p_id_cap) {
                            return;
                        }
                        // If we drop on the wrapper and it wasn't caught by a specific tab/gap
                        // then target the absolute end of the pane
                        if let Some(pane) = this.state.layout.find_pane(&p_id_cap) {
                            let target = pane.tabs.len();
                            if f_p == p_id_cap {
                                this.state.reorder_tabs_id(&p_id_cap, f_t, target);
                            } else {
                                this.state.move_tab_to_pane_id(&f_p, f_t, &p_id_cap);
                            }
                        }
                        this.drop_target_idx = None;
                        this.drop_target_pane = None;
                        this.dragging_tab = None;
                        this.reconcile_watchers(cx);
                        this.save_workspace(cx);
                        cx.notify();
                    });
                }
            })
            .on_drop({
                let h = h.clone();
                let pane_id = p_id.clone();
                move |data: &FileDragData, _, cx| {
                    if h.read(cx)
                        .state
                        .find_pane(&pane_id)
                        .is_some_and(|pane| pane.active_tab().is_tool())
                    {
                        return;
                    }
                    let directories = h.read(cx).tab_drop_directories(data);
                    h.update(cx, |this, cx| {
                        // Each tab opens just after the active one: the last first keeps their order.
                        for path in directories.into_iter().rev() {
                            this.add_tab(&pane_id, path, false, cx);
                        }
                    });
                }
            })
            .child(tab_bar)
    }
}

impl OxydeApp {
    /// A tab at the starting location: home, or the system drive on Windows.
    pub(crate) fn add_home_tab(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let path = if cfg!(target_os = "windows") {
            // The system drive, which is not always C:.
            format!(
                "{}/",
                std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
            )
        } else {
            crate::ui::workspace::WorkspaceState::home_location()
        };
        self.add_tab(pane_id, path, true, cx);
    }
}

/// Records the width of tab `index`, the room it takes when dragged.
fn width_probe(strip: &crate::ui::workspace::TabStripState, index: usize) -> impl IntoElement {
    let widths = strip.tab_widths.clone();
    canvas(
        |_, _, _| (),
        move |bounds, _, _, _| {
            let mut widths = widths.borrow_mut();
            if widths.len() <= index {
                widths.resize(index + 1, 0.0);
            }
            widths[index] = bounds.size.width.as_f32();
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tab_drop_tests {
    use super::update_tab_drop_target;

    #[test]
    fn tabs_between_the_source_and_the_target_make_room_in_one_strip() {
        use super::tab_shift;
        let shift = |index, target| tab_shift("a", index, ("a", 1), Some(("a", target)), 10.0);
        // Dragged right to the end of four tabs: the next two close the source's place.
        assert_eq!(
            [0, 1, 2, 3].map(|index| shift(index, 4)),
            [0.0, 0.0, -10.0, -10.0]
        );
        // Dragged left before the first tab: it moves right.
        assert_eq!(
            [0, 1, 2, 3].map(|index| shift(index, 0)),
            [10.0, 0.0, 0.0, 0.0]
        );
        // Over its own slot: nothing moves.
        assert_eq!([0, 1, 2, 3].map(|index| shift(index, 1)), [0.0; 4]);
        // Out of every strip: the source closes its hole.
        assert_eq!(
            [0, 1, 2, 3].map(|index| tab_shift("a", index, ("a", 1), None, 10.0)),
            [0.0, 0.0, -10.0, -10.0]
        );
    }

    #[test]
    fn another_strip_opens_the_target_while_the_source_closes_its_hole() {
        use super::tab_shift;
        let target = Some(("b", 1));
        assert_eq!(
            [0, 1, 2].map(|index| tab_shift("b", index, ("a", 0), target, 10.0)),
            [0.0, 10.0, 10.0]
        );
        assert_eq!(
            [0, 1, 2].map(|index| tab_shift("a", index, ("a", 0), target, 10.0)),
            [0.0, -10.0, -10.0]
        );
    }
    use crate::ui::workspace::WorkspaceState;

    #[test]
    fn moving_from_a_tab_boundary_to_free_space_targets_the_actual_append_slot() {
        let mut state = WorkspaceState::new();
        let source = state.active_pane_id.clone();
        state.add_tab(&source, "dragged".into(), true);
        let dragged = state.find_pane(&source).unwrap().tabs[1].id.clone();
        let destination = state.add_panel_right().unwrap();
        state.add_tab(&destination, "second".into(), true);
        state.add_tab(&destination, "third".into(), true);
        let append_slot = state.find_pane(&destination).unwrap().tabs.len();
        let mut target_pane = Some(destination.clone());
        let mut target_index = Some(1);

        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            &source,
            1,
            &destination,
            append_slot,
        );
        assert_eq!(target_pane.as_deref(), Some(destination.as_str()));
        assert_eq!(target_index, Some(append_slot));

        state.move_tab_to_pane_id(&source, 1, &destination);
        assert_eq!(
            state.find_pane(&destination).unwrap().tabs[target_index.unwrap()].id,
            dragged
        );
    }
    #[test]
    fn same_pane_free_space_marker_matches_the_reordered_tab() {
        let mut state = WorkspaceState::new();
        let pane_id = state.active_pane_id.clone();
        for path in ["second", "third", "fourth"] {
            state.add_tab(&pane_id, path.into(), true);
        }
        let dragged = state.find_pane(&pane_id).unwrap().tabs[0].id.clone();
        let append_slot = state.find_pane(&pane_id).unwrap().tabs.len();
        let mut target_pane = Some(pane_id.clone());
        let mut target_index = Some(2);
        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            &pane_id,
            0,
            &pane_id,
            append_slot,
        );
        assert_eq!(target_index, Some(append_slot));
        state.reorder_tabs_id(&pane_id, 0, target_index.unwrap());
        assert_eq!(
            state.find_pane(&pane_id).unwrap().tabs.last().unwrap().id,
            dragged
        );
    }

    #[test]
    fn tab_half_refines_wrapper_target_and_noop_targets_the_source_slot() {
        let mut target_pane = None;
        let mut target_index = None;
        // Mouse capture handles the wrapper, then the half of the hovered tab.
        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            "source",
            0,
            "target",
            4,
        );
        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            "source",
            0,
            "target",
            1,
        );
        assert_eq!(target_pane.as_deref(), Some("target"));
        assert_eq!(target_index, Some(1));
        // The next event over the + button/free space restores the append slot.
        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            "source",
            0,
            "target",
            4,
        );
        assert_eq!(target_index, Some(4));
        // Moving the last source tab to its own pane's end leaves it in its slot.
        update_tab_drop_target(
            &mut target_pane,
            &mut target_index,
            "source",
            3,
            "source",
            4,
        );
        assert_eq!(target_pane.as_deref(), Some("source"));
        assert_eq!(target_index, Some(3));
        // Both adjacent boundaries around the source tab are also no-ops.
        for slot in [1, 2] {
            update_tab_drop_target(&mut target_pane, &mut target_index, "other", 0, "source", 4);
            update_tab_drop_target(
                &mut target_pane,
                &mut target_index,
                "source",
                1,
                "source",
                slot,
            );
            assert_eq!(target_pane.as_deref(), Some("source"));
            assert_eq!(target_index, Some(1));
        }
    }

    #[test]
    fn overflow_tab_targets_are_clipped_to_the_visible_scroll_viewport() {
        use super::tab_drop_zone_contains_pointer;
        use gpui::{point, px, size, Bounds};
        let viewport = Bounds::new(point(px(40.0), px(20.0)), size(px(200.0), px(32.0)));
        let left_half = Bounds::new(point(px(0.0), px(20.0)), size(px(60.0), px(32.0)));
        assert!(!tab_drop_zone_contains_pointer(
            left_half,
            viewport,
            point(px(20.0), px(30.0))
        ));
        assert!(tab_drop_zone_contains_pointer(
            left_half,
            viewport,
            point(px(50.0), px(30.0))
        ));
        let offscreen_half = Bounds::new(point(px(260.0), px(20.0)), size(px(60.0), px(32.0)));
        assert!(!tab_drop_zone_contains_pointer(
            offscreen_half,
            viewport,
            point(px(280.0), px(30.0))
        ));
        assert!(!tab_drop_zone_contains_pointer(
            offscreen_half,
            viewport,
            point(px(260.0), px(20.0))
        ));
        assert!(!tab_drop_zone_contains_pointer(
            left_half,
            viewport,
            point(px(50.0), px(60.0))
        ));
    }
}
