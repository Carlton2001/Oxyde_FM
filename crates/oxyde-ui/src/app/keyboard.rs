use super::*;
use crate::shortcuts::Command;
use crate::workspace::ViewMode;

impl OxydeApp {
    pub(super) fn file_keyboard_enabled(&self, window: &Window) -> bool {
        self.state
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|pane| !pane.active_tab().is_tool())
            && self.focus_handle.is_focused(window)
            && self.network_dialog.is_none()
            && self.remote_login.is_none()
            && self.editing_path.is_none()
            && self.settings_confirmation.is_none()
            && self.network_force_confirmation.is_none()
            && self.pending_trash_delete.is_none()
            && self.file_operation_notice.is_none()
            && self.quit_confirmation.is_none()
            && self.open_many.is_none()
            && self.run_program.is_none()
    }

    /// Whether the active tab shows a quick search, which Escape ends.
    pub(super) fn shows_quick_search(&self) -> bool {
        self.state
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|pane| {
                let tab = pane.active_tab();
                !tab.search_text.is_empty()
                    || crate::app::search::parse_search_path(&tab.path).is_some()
            })
    }

    pub(super) fn refresh_active_view(&mut self, window: &Window, cx: &mut Context<Self>) {
        let groups = self.regions.groups.is_focused(window) && self.region_focused(window);
        if !self.file_keyboard_enabled(window) && !groups {
            return;
        }
        let id = self.state.active_pane_id.clone();
        if let Some(pane) = self.state.find_pane(&id) {
            let index = pane.active_tab_index;
            let path = pane.active_tab().path.clone();
            let tab_id = pane.active_tab().id.clone();
            self.retry_unfinished_search(&tab_id);
            crate::components::file_list::retry_failed_thumbnails(cx);
            self.refresh_tab_files(&id, index, path, cx);
        }
    }

    /// Shows or hides hidden files everywhere, as the setting does.
    pub(crate) fn toggle_hidden_files(&mut self, cx: &mut Context<Self>) {
        self.show_hidden = !self.show_hidden;
        self.refresh_all_tabs(cx);
        self.save_preferences(cx);
    }

    pub(super) fn handle_file_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The sidebar and the settings take the window's commands, not the files'.
        let from_region = self.region_focused(window);
        if !self.file_keyboard_enabled(window) && !from_region {
            return false;
        }
        let key = &event.keystroke;
        let m = key.modifiers;
        if m.platform || m.function {
            return false;
        }
        if from_region && !Command::find(key).is_some_and(Command::of_window) {
            return false;
        }
        // AltGr, which Windows reports as Ctrl+Alt, types a character on some layouts
        // (AltGr+C is « ć » in Polish): that key is typing, never a shortcut.
        let alt_gr_text = m.control && m.alt && key.key_char.is_some();
        // Arrows, Home, End and the pages move the cursor, Ctrl keeping the selection;
        // Ctrl with the pages changes tabs instead.
        let arrow = !m.alt
            && match key.key.as_str() {
                "up" | "down" | "left" | "right" | "home" | "end" => true,
                "pageup" | "pagedown" => !m.control,
                _ => false,
            };
        let command = (!alt_gr_text && !arrow)
            .then(|| Command::find(key))
            .flatten();
        if command.is_none() && !arrow {
            // AltGr, which Windows reports as Ctrl+Alt, types `~` on some layouts.
            let alt_gr = m.control && m.alt;
            if (m.control || m.alt) && !alt_gr {
                return false;
            }
            let Some(text) = key.key_char.as_deref() else {
                return false;
            };
            if self.starts_path(text) {
                let pane_id = self.state.active_pane_id.clone();
                self.begin_breadcrumb_typing(pane_id, text.to_owned(), window, cx);
                return true;
            }
            return !alt_gr && self.type_select(text, cx);
        }
        // Menus retain the selected files and active pane. Dismiss them when a
        // file shortcut is used, while leaving unrelated keys to the menu.
        let had_menus = !self.context_menus.is_empty();
        if had_menus {
            self.context_menus.clear();
            cx.notify();
        }
        let pane_id = self.state.active_pane_id.clone();
        let Some(pane) = self.state.find_pane(&pane_id) else {
            return false;
        };
        let path = pane.active_tab().path.clone();
        let parent = crate::paths::parent_location(&path, &self.places.drives);
        let Some(command) = command else {
            self.move_file_selection(key.key.as_str(), m, cx);
            return true;
        };
        match command {
            Command::ContextMenu => self.open_keyboard_context_menu(cx),
            Command::SelectAll => self.execute_tout_selectionner(cx),
            Command::SelectNone => self.deselect_all(&pane_id, cx),
            Command::InvertSelection => self.invert_selection(&pane_id, cx),
            Command::Copy => self.execute_copier(cx),
            Command::CopyPath => self.execute_copy_text(false, cx),
            Command::CopyName => self.execute_copy_text(true, cx),
            Command::Cut => self.execute_couper(cx),
            Command::Paste => self.execute_coller(cx),
            // Held, the key would link the link it just made, again and again.
            Command::CreateLink | Command::PasteLink if event.is_held => {}
            Command::CreateLink => self.create_links_of_selection(cx),
            Command::PasteLink => self.paste_links(cx),
            Command::Undo => self.execute_undo(cx),
            Command::Redo => self.execute_redo(cx),
            Command::Delete | Command::DeletePermanently => {
                self.shift_delete = command == Command::DeletePermanently;
                self.on_action_supprimer(&Supprimer, window, cx);
            }
            Command::Refresh => self.refresh_active_view(window, cx),
            Command::CalculateSizes => self.calculate_sizes(cx),
            Command::Viewer => self.toggle_viewer(cx),
            Command::Open => self.execute_ouvrir(cx),
            Command::OpenInNewTab => self.open_selection_in_new_tabs(cx),
            Command::OpenInNewWindow => self.open_selection_in_new_windows(cx),
            Command::ToggleCursor => self.toggle_cursor_selection(cx),
            Command::EndSearch => {
                // Escape closes a menu first, then the rail's pinned folders.
                if had_menus || self.pinned_rail_open.is_some() || !self.shows_quick_search() {
                    return had_menus;
                }
                let tab = pane.active_tab();
                let filtered = tab
                    .results()
                    .is_some_and(|results| !results.text().is_empty());
                let tab_id = tab.id.clone();
                if filtered {
                    // The text that narrows the results goes before the search.
                    self.clear_results_text(&tab_id, cx);
                } else {
                    self.clear_quick_search(&tab_id, cx);
                }
            }
            Command::Rename => self.execute_renommer(window, cx),
            Command::Properties => {
                let tab = pane.active_tab();
                if let Some(path) = tab.selection_snapshot().shown.first().cloned() {
                    self.open_properties_for_paths(self.context_action_paths(&path), window, cx);
                } else {
                    // Without a selection, the folder's, as its background menu offers.
                    match tab.path.clone().as_str() {
                        "trash://" => self.open_trash_settings(window, cx),
                        "__network_vincinity__" => crate::platform::platform()
                            .show_properties_dialog("__network_vincinity__"),
                        path => self.open_file_properties(path.to_string(), window, cx),
                    }
                }
            }
            Command::BackOrUp => {
                if !pane.active_tab().back_stack.is_empty() {
                    self.go_back(&pane_id, cx);
                } else if let Some(parent) = parent {
                    self.navigate_to(&pane_id, parent, cx);
                }
            }
            Command::Up => {
                if let Some(parent) = parent {
                    self.navigate_to(&pane_id, parent, cx);
                }
            }
            Command::Back => self.go_back(&pane_id, cx),
            Command::Forward => self.go_forward(&pane_id, cx),
            Command::ToggleHidden => self.toggle_hidden_files(cx),
            Command::Terminal => self.open_terminal_for_selection(cx),
            Command::QuickSearch => self.open_quick_search(&pane_id, window, cx),
            Command::Location => self.begin_breadcrumb_edit(pane_id.clone(), window, cx),
            Command::SplitPanel => self.add_panel_right(cx),
            Command::NewFolder => self.create_new_folder(&pane_id, cx),
            Command::ReopenClosedTab => self.reopen_closed_tab(cx),
            Command::NextTab | Command::PreviousTab => {
                let count = pane.tabs.len();
                let step = if command == Command::PreviousTab {
                    count - 1
                } else {
                    1
                };
                let index = (pane.active_tab_index + step) % count;
                self.switch_tab(&pane_id, index, cx);
            }
            // The regions' own handler takes them first; here, a chooser's.
            Command::NextRegion | Command::PreviousRegion => {}
            Command::ZoomIn => self.set_ui_rem_size(self.ui_rem_size() + 1, window, cx),
            Command::ZoomOut => {
                self.set_ui_rem_size(self.ui_rem_size().saturating_sub(1), window, cx)
            }
            Command::ZoomReset => self.set_ui_rem_size(16, window, cx),
            Command::NewTab => self.add_home_tab(&pane_id, cx),
            Command::CloseTab => {
                let index = pane.active_tab_index;
                self.close_tab(&pane_id, index, cx);
            }
            Command::GoToTab => {
                let place = key.key.parse::<usize>().unwrap_or(1).saturating_sub(1);
                if place < pane.tabs.len() {
                    self.switch_tab(&pane_id, place, cx);
                }
            }
            Command::MoveTabLeft | Command::MoveTabRight => {
                let from = pane.active_tab_index;
                // `reorder_tabs_id` takes the place before which the tab goes.
                let to = if command == Command::MoveTabLeft {
                    from.checked_sub(1)
                } else {
                    (from + 1 < pane.tabs.len()).then_some(from + 2)
                };
                if let Some(to) = to {
                    self.state.reorder_tabs_id(&pane_id, from, to);
                    self.save_workspace(cx);
                    cx.notify();
                }
            }
            Command::NewWindow => self.open_new_window(cx),
            Command::Settings => {
                // Closed, the settings give the keyboard back to the files.
                if self.regions.settings.is_focused(window) {
                    window.focus(&self.focus_handle, cx);
                }
                self.toggle_settings(window, cx)
            }
            Command::Help => self.open_shortcuts(window, cx),
            Command::ViewDetails => self.set_view_mode(&pane_id, ViewMode::Details, cx),
            Command::ViewTiles => self.set_view_mode(&pane_id, ViewMode::Tiles, cx),
            Command::ViewGrid => self.set_view_mode(&pane_id, ViewMode::Grid, cx),
            Command::GridLarger | Command::GridSmaller => {
                if pane.active_tab().view_mode == ViewMode::Grid {
                    let size = self.grid_size().step(command == Command::GridLarger);
                    self.set_grid_size(size, cx);
                } else {
                    self.set_view_mode(&pane_id, ViewMode::Grid, cx);
                }
            }
        }
        true
    }
}
