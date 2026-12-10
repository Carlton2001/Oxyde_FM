use super::*;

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
    }

    pub(super) fn refresh_active_view(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.file_keyboard_enabled(window) {
            return;
        }
        let id = self.state.active_pane_id.clone();
        if let Some(pane) = self.state.find_pane(&id) {
            let index = pane.active_tab_index;
            let path = pane.active_tab().path.clone();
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
        if !self.file_keyboard_enabled(window) {
            return false;
        }
        let key = &event.keystroke;
        let m = key.modifiers;
        if m.platform || m.function {
            return false;
        }
        // AltGr, which Windows reports as Ctrl+Alt, types a character on some layouts
        // (AltGr+C is « ć » in Polish): that key is typing, never a shortcut.
        let alt_gr_text = m.control && m.alt && key.key_char.is_some();
        // Menus retain the selected files and active pane. Dismiss them when a
        // file shortcut is used, while leaving unrelated keys to the menu.
        let recognized = !alt_gr_text
            && matches!(
                (key.key.as_str(), m.control, m.alt, m.shift),
                (
                    "up" | "down" | "left" | "right" | "delete" | "tab",
                    false,
                    false,
                    _
                ) | ("enter" | "f2" | "backspace" | "f5", false, false, false)
                    | ("enter" | "up" | "left" | "right" | "v", false, true, false)
                    | (
                        "c" | "z" | "n" | "tab" | "pageup" | "pagedown" | "+" | "=" | "add" | ".",
                        true,
                        false,
                        _
                    )
                    | (
                        "a" | "i"
                            | "x"
                            | "v"
                            | "y"
                            | "r"
                            | "f"
                            | "l"
                            | "h"
                            | "-"
                            | "subtract"
                            | "0",
                        true,
                        false,
                        false
                    )
                    | ("a" | "t", true, false, true)
                    | ("c", true, true, false)
                    | ("s", false, true, true)
                    | ("menu", false, false, _)
                    | ("f10", false, false, true)
            );
        if !recognized {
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
        if !self.context_menus.is_empty() {
            self.context_menus.clear();
            cx.notify();
        }
        let pane_id = self.state.active_pane_id.clone();
        let Some(pane) = self.state.find_pane(&pane_id) else {
            return false;
        };
        let path = pane.active_tab().path.clone();
        let parent = crate::ui::paths::parent_location(&path, &self.places.drives);
        match (key.key.as_str(), m.control, m.alt, m.shift) {
            ("up" | "down" | "left" | "right", false, false, shift) => {
                self.move_file_selection(key.key.as_str(), shift, cx)
            }
            ("menu" | "f10", false, false, _) => self.open_keyboard_context_menu(cx),
            ("a", true, false, false) => self.execute_tout_selectionner(cx),
            ("a", true, false, true) => self.deselect_all(&pane_id, cx),
            ("i", true, false, false) => self.invert_selection(&pane_id, cx),
            ("c", true, false, false) => self.execute_copier(cx),
            ("c", true, false, true) => self.execute_copy_text(false, cx),
            ("c", true, true, false) => self.execute_copy_text(true, cx),
            ("x", true, false, false) => self.execute_couper(cx),
            ("v", true, false, false) => self.execute_coller(cx),
            ("z", true, false, false) => self.execute_undo(cx),
            ("y", true, false, false) | ("z", true, false, true) => self.execute_redo(cx),
            ("delete", false, false, shift) => {
                self.shift_delete = shift;
                self.on_action_supprimer(&Supprimer, window, cx);
            }
            ("f5", false, false, false) | ("r", true, false, false) => {
                self.refresh_active_view(window, cx)
            }
            ("s", false, true, true) => self.calculate_sizes(cx),
            ("v", false, true, false) => self.toggle_viewer(cx),
            ("enter", false, false, false) => self.execute_ouvrir(cx),
            ("f2", false, false, false) => self.execute_renommer(window, cx),
            ("enter", false, true, false) => {
                let tab = pane.active_tab();
                if let Some(path) = tab.selected_paths.iter().next().cloned() {
                    self.open_properties_for_paths(self.context_action_paths(&path), window, cx);
                } else {
                    // Without a selection, the folder's, as its background menu offers.
                    match tab.path.clone().as_str() {
                        "trash://" => self.open_trash_settings(window, cx),
                        "__network_vincinity__" => oxyde_lib::platform::platform()
                            .show_properties_dialog("__network_vincinity__"),
                        path => self.open_file_properties(path.to_string(), window, cx),
                    }
                }
            }
            ("backspace", false, false, false) => {
                if !pane.active_tab().back_stack.is_empty() {
                    self.go_back(&pane_id, cx);
                } else if let Some(parent) = parent {
                    self.navigate_to(&pane_id, parent, cx);
                }
            }
            ("up", false, true, false) => {
                if let Some(parent) = parent {
                    self.navigate_to(&pane_id, parent, cx);
                }
            }
            ("left", false, true, false) => self.go_back(&pane_id, cx),
            ("right", false, true, false) => self.go_forward(&pane_id, cx),
            ("h", true, false, false) => self.toggle_hidden_files(cx),
            // AZERTY layouts type the full stop with Shift.
            (".", true, false, _) => self.open_terminal_for_selection(cx),
            ("f", true, false, false) => self.open_quick_search(&pane_id, window, cx),
            ("l", true, false, false) => self.begin_breadcrumb_edit(pane_id.clone(), window, cx),
            ("n", true, false, false) => self.add_panel_right(cx),
            ("n", true, false, true) => self.create_new_folder(&pane_id, cx),
            ("t", true, false, true) => self.reopen_closed_tab(cx),
            ("tab", true, false, previous)
            | ("pageup", true, false, previous)
            | ("pagedown", true, false, previous) => {
                let previous = previous || key.key == "pageup";
                let count = pane.tabs.len();
                let index = (pane.active_tab_index + if previous { count - 1 } else { 1 }) % count;
                self.switch_tab(&pane_id, index, cx);
            }
            ("tab", false, false, previous) => {
                let mut ids = Vec::new();
                self.state.layout.visit_panes(&mut |pane| {
                    if !pane.active_tab().is_tool() {
                        ids.push(pane.id.clone());
                    }
                });
                if let Some(index) = ids.iter().position(|id| id == &pane_id) {
                    let next = (index + if previous { ids.len() - 1 } else { 1 }) % ids.len();
                    self.activate_pane(&ids[next], cx);
                    cx.notify();
                }
            }
            ("+" | "=" | "add", true, false, _) => {
                self.set_ui_rem_size(self.ui_rem_size() + 1, window, cx)
            }
            ("-" | "subtract", true, false, false) => {
                self.set_ui_rem_size(self.ui_rem_size().saturating_sub(1), window, cx)
            }
            ("0", true, false, false) => self.set_ui_rem_size(16, window, cx),
            _ => return false,
        }
        true
    }
}
