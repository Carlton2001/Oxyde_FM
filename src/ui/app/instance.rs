//! What later launches and FileManager1 callers ask the running Oxyde to show: new tabs
//! in the main window, items selected in their folder, or their Properties; and what
//! the desktop portal asks for: a file, in a window of its own.
use super::OxydeApp;
use futures::StreamExt;
use gpui::Context;
use oxyde_lib::platform::{InstanceMessage, InstanceRequest};

/// Items grouped by folder, folders in the order their first item came. A root, in
/// no folder, is shown itself, nothing selected.
pub(super) fn by_folder(items: Vec<String>) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for item in items {
        let Some(folder) = std::path::Path::new(&item)
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned())
        else {
            if !groups
                .iter()
                .any(|(known, members)| members.is_empty() && shows(known, &item))
            {
                groups.push((item, Vec::new()));
            }
            continue;
        };
        match groups
            .iter_mut()
            .find(|(known, members)| !members.is_empty() && *known == folder)
        {
            Some((_, members)) => members.push(item),
            None => groups.push((folder, vec![item])),
        }
    }
    groups
}

/// Whether a tab on `shown` already shows `folder`, as the platform compares names:
/// on Windows, whatever the case, the separators and the `\\?\` prefix.
pub(super) fn shows(shown: &str, folder: &str) -> bool {
    crate::ui::paths::paths_match(shown, folder)
}

impl OxydeApp {
    /// The session saved at the last exit, with each received location in a new tab
    /// after it, the last one active.
    pub(crate) fn add_startup_locations(&mut self, locations: &[String]) {
        let pane = self.state.active_pane_id.clone();
        for location in locations {
            self.state.add_tab(&pane, location.clone(), true);
        }
    }

    pub(crate) fn receive_instance_requests(
        &mut self,
        mut requests: futures::channel::mpsc::UnboundedReceiver<InstanceMessage>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(message) = requests.next().await {
                let token = message.activation_token.clone();
                if matches!(message.request, InstanceRequest::NewWindow) {
                    let Some(app) = this.upgrade() else { break };
                    log::info!("received from another process: a new window");
                    let window = cx.update(|cx| {
                        if app.read(cx).browsing_window_count() == 0 {
                            super::main_windows::lifecycle::open(app, cx)
                        } else {
                            let state = crate::ui::workspace::WorkspaceState::new();
                            super::main_windows::lifecycle::open_new(app, state, None, cx)
                        }
                    });
                    if let Some(window) = window {
                        let _ = window.update(cx, move |_, window, _| {
                            window.activate_window_with_token(token)
                        });
                    }
                    continue;
                }
                let Ok(shown) = this.update(cx, |this, cx| {
                    this.show_instance_request(message.request, cx)
                }) else {
                    break;
                };
                let Some((window, properties)) = shown else {
                    continue;
                };
                // Oxyde started for a file chooser, or its main window closed while one
                // stayed open: the window opens now, on the tabs just added.
                let window = match window {
                    Some(window) => window,
                    None => {
                        let Some(app) = this.upgrade() else { break };
                        let Some(window) =
                            cx.update(|cx| super::main_windows::lifecycle::open(app, cx))
                        else {
                            continue;
                        };
                        window
                    }
                };
                // Properties windows open from the main window, outside the update above.
                let this = this.clone();
                let _ = window.update(cx, move |_, window, cx| {
                    window.activate_window_with_token(token);
                    if !properties.is_empty() {
                        let _ = this.update(cx, |this, cx| {
                            this.open_properties_for_paths(properties, window, cx)
                        });
                    }
                });
            }
        })
        .detach();
    }

    /// Opens the tabs a request names, and returns the main window to bring forward,
    /// None when it is not open yet, with the items whose Properties open there. A
    /// file chooser has a window of its own.
    fn show_instance_request(
        &mut self,
        request: InstanceRequest,
        cx: &mut Context<Self>,
    ) -> Option<(Option<gpui::AnyWindowHandle>, Vec<String>)> {
        log::info!("received from another process: {request:?}");
        if !matches!(request, InstanceRequest::ChooseFile(_)) {
            self.enter_browsing();
        }
        let pane = self.state.active_pane_id.clone();
        let properties = match request {
            InstanceRequest::Folders(folders) => {
                for folder in folders {
                    self.add_tab(&pane, folder, true, cx);
                }
                Vec::new()
            }
            InstanceRequest::Items(items) => {
                for (folder, members) in by_folder(items) {
                    // The folder often just opened for these items: the program that
                    // shows a file in its folder opens the folder first.
                    let shown = self
                        .state
                        .find_pane(&pane)
                        .is_some_and(|pane| shows(&pane.active_tab().path, &folder));
                    if !shown {
                        self.add_tab(&pane, folder, true, cx);
                    }
                    if !members.is_empty() {
                        self.select_received_items(members, cx);
                    }
                }
                Vec::new()
            }
            InstanceRequest::Properties(items) => items,
            InstanceRequest::NewWindow => Vec::new(),
            InstanceRequest::ChooseFile(request) => {
                self.open_file_chooser(*request, cx);
                return None;
            }
        };
        Some((self.current_main_window(), properties))
    }

    /// Shows `folder` in the main window, in a new tab unless the active one shows it,
    /// with `item` selected; returns the window to bring forward, if it is open.
    pub(crate) fn show_in_main_window(
        &mut self,
        folder: String,
        item: Option<String>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyWindowHandle> {
        self.enter_browsing();
        let pane = self.state.active_pane_id.clone();
        let shown = self
            .state
            .find_pane(&pane)
            .is_some_and(|pane| shows(&pane.active_tab().path, &folder));
        if !shown {
            self.add_tab(&pane, folder, true, cx);
        }
        if let Some(item) = item {
            self.select_received_items(vec![item], cx);
        }
        cx.notify();
        self.current_main_window()
    }

    /// Selects `items` in the active tab, which shows their folder, and scrolls to the
    /// first once the listing is there.
    fn select_received_items(&mut self, items: Vec<String>, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        let width = self
            .pane_sizes
            .get(&pane_id)
            .map_or(self.list_width, |size| size.width);
        let Some(pane) = self.state.find_pane_mut(&pane_id) else {
            return;
        };
        let tab = pane.active_tab_mut();
        tab.selected_paths.clear();
        tab.selected_paths.extend(items.iter().cloned());
        tab.selection_anchor = items.first().cloned();
        tab.keyboard_cursor = items.first().cloned();
        tab.pending_reveal = items.first().cloned();
        if matches!(tab.load_status, crate::ui::workspace::TabLoadStatus::Ready) {
            tab.reveal_pending_item(width);
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "instance/tests/groups.rs"]
mod tests;
