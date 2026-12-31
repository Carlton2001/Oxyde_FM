//! The main window's regions, which F6 and Tab go through as Explorer's and GTK's do:
//! the sidebar, then the panes from left to right, each with its location and files, a
//! duplicates tab's groups between them, or the settings, and the operations of this window waiting for an answer. Each
//! region is one stop, its arrows moving within it.
use super::OxydeApp;
use crate::components::popup::keyboard;
use crate::shortcuts::Command;
use gpui::*;
use oxyde_fs::systems::file_ops::OperationProgress;

/// The keyboard's handles on the regions that are not the file list, which the root
/// itself holds.
pub(crate) struct RegionFocus {
    pub(crate) sidebar: FocusHandle,
    pub(crate) settings: FocusHandle,
    /// The table of groups of the duplicates tab the active pane shows.
    pub(crate) groups: FocusHandle,
    /// The notification of an operation waiting for an answer, and which one it is on.
    pub(crate) question: FocusHandle,
    pub(crate) question_of: Option<String>,
    /// A search found duplicates: their table takes the keyboard from the files at the
    /// next frame.
    pub(crate) groups_wanted: bool,
    /// The sidebar entry the keyboard is on, by `sidebar_keys::item_key`.
    pub(crate) sidebar_cursor: Option<String>,
    /// The sidebar entry a menu was opened on, by `sidebar_keys::item_key`, with that
    /// menu's scroll handle, which tells it from any menu opened since.
    pub(crate) sidebar_menu: Option<(String, UniformListScrollHandle)>,
    /// The settings' list of shortcuts, in its language, while shown instead of the
    /// preferences.
    pub(crate) shortcuts: Option<(crate::i18n::Language, Entity<super::viewer::Viewer>)>,
}

impl RegionFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            sidebar: cx.focus_handle(),
            settings: cx.focus_handle(),
            groups: cx.focus_handle(),
            question: cx.focus_handle(),
            question_of: None,
            groups_wanted: false,
            sidebar_cursor: None,
            sidebar_menu: None,
            shortcuts: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Region {
    Sidebar,
    Settings,
    /// A pane's path, edited as Ctrl+L does.
    Location(String),
    /// The groups of a duplicates tab, over their copies.
    Groups(String),
    Files(String),
    /// The notification of an operation that asks something, whose question it brings back.
    Question(String),
}

impl OxydeApp {
    /// No dialog or menu holds the keyboard, and no name is being edited.
    fn regions_available(&self) -> bool {
        self.chooser.is_none()
            && self.context_menus.is_empty()
            && self.network_dialog.is_none()
            && self.remote_login.is_none()
            && self.editing_path.is_none()
            && !self.inline_rename
            && self.settings_confirmation.is_none()
            && self.network_force_confirmation.is_none()
            && self.pending_trash_delete.is_none()
            && self.file_operation_notice.is_none()
            && self.quit_confirmation.is_none()
            && self.open_many.is_none()
    }

    /// Whether the sidebar, the settings, the groups of duplicates or a waiting operation hold
    /// the keyboard, no dialog taking it.
    pub(super) fn region_focused(&self, window: &Window) -> bool {
        (self.regions.sidebar.is_focused(window)
            || self.regions.settings.is_focused(window)
            || self.regions.groups.is_focused(window)
            || self.regions.question.is_focused(window))
            && self.regions_available()
    }

    /// In the order the keyboard goes through, those `waiting` for an answer last.
    fn regions(&self, waiting: Vec<String>) -> Vec<Region> {
        let mut regions = Vec::new();
        if !self.sidebar_collapsed {
            regions.push(Region::Sidebar);
        }
        self.state.layout.visit_panes(&mut |pane| {
            if pane.active_tab().is_settings() {
                regions.push(Region::Settings);
            } else if !pane.active_tab().is_tool() {
                regions.push(Region::Location(pane.id.clone()));
                if pane.active_tab().duplicate_groups().is_some() {
                    regions.push(Region::Groups(pane.id.clone()));
                }
                regions.push(Region::Files(pane.id.clone()));
            }
        });
        regions.extend(waiting.into_iter().map(Region::Question));
        regions
    }

    /// The operations whose notification, in this window, waits for an answer.
    fn questions_shown(&self) -> Vec<String> {
        self.waiting_here(self.file_ops.list_active_progress())
    }

    fn waiting_here(&self, operations: Vec<OperationProgress>) -> Vec<String> {
        let operations = operations.into_iter();
        operations
            .filter(|op| crate::components::operations::waits_for_answer(&op.status, op.asking))
            .filter(|op| self.shows_progress_of(&op.id))
            .map(|op| op.id)
            .collect()
    }

    /// Whether the keyboard is on the notification of `operation`.
    pub(crate) fn on_question(&self, operation: &str, window: &Window) -> bool {
        self.regions.question_of.as_deref() == Some(operation)
            && self.regions.question.is_focused(window)
    }

    /// The files take the keyboard back from a notification that waits no more.
    pub(super) fn settle_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.regions.question.is_focused(window) {
            return;
        }
        if self.question_left(&self.questions_shown()) {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// Whether the notification the keyboard went to is no longer `waiting`.
    fn question_left(&self, waiting: &[String]) -> bool {
        let on = self.regions.question_of.as_ref();
        !on.is_some_and(|on| waiting.contains(on))
    }

    fn current_region(&self, window: &Window) -> Region {
        if self.regions.sidebar.is_focused(window) {
            Region::Sidebar
        } else if self.regions.settings.is_focused(window) {
            Region::Settings
        } else if self.regions.groups.is_focused(window) {
            Region::Groups(self.state.active_pane_id.clone())
        } else if self.regions.question.is_focused(window) {
            Region::Question(self.regions.question_of.clone().unwrap_or_default())
        } else if self.breadcrumb_editing {
            Region::Location(
                self.breadcrumb_pane_id
                    .clone()
                    .unwrap_or_else(|| self.state.active_pane_id.clone()),
            )
        } else {
            Region::Files(self.state.active_pane_id.clone())
        }
    }

    /// F6, Tab and their Shift go to the next or previous region; the sidebar's and the
    /// settings' own keys go to them. True when a region took the key.
    pub(super) fn region_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.regions_available() {
            return false;
        }
        let keystroke = &event.keystroke;
        let current = self.current_region(window);
        if let Some(command @ (Command::NextRegion | Command::PreviousRegion)) =
            Command::find(keystroke)
        {
            self.step_region(current, command == Command::NextRegion, window, cx);
            return true;
        }
        let escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
        match current {
            Region::Sidebar | Region::Settings | Region::Question(_) if escape => {
                self.enter_files(window, cx);
                true
            }
            Region::Groups(pane) if escape => {
                // As in the files, Escape empties the search field first.
                let filtered = self
                    .state
                    .find_pane(&pane)
                    .map(|pane| pane.active_tab())
                    .filter(|tab| !tab.search_text.is_empty())
                    .map(|tab| tab.id.clone());
                match filtered {
                    Some(tab) => self.clear_duplicate_text(&tab, cx),
                    None => self.enter_files(window, cx),
                }
                true
            }
            Region::Groups(pane) => self.duplicate_groups_key(&pane, keystroke, window, cx),
            // Released, they click the notification.
            Region::Question(_) => {
                matches!(keystroke.key.as_str(), "enter" | "space")
                    && !keystroke.modifiers.modified()
            }
            Region::Sidebar => self.sidebar_key(keystroke, window, cx),
            Region::Settings if self.shortcuts_key(keystroke, cx) => true,
            Region::Settings => {
                let walks = matches!(
                    keystroke.key.as_str(),
                    "up" | "down" | "home" | "end" | "left" | "right" | "enter" | "space"
                );
                if !walks || keystroke.modifiers.modified() {
                    return false;
                }
                // A row's action updates this view, which is being updated now.
                let key = keystroke.key.clone();
                window.defer(cx, move |window, cx| {
                    keyboard::pane_key(&key, window, cx);
                });
                true
            }
            _ => false,
        }
    }

    fn step_region(
        &mut self,
        current: Region,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let regions = self.regions(self.questions_shown());
        let count = regions.len();
        let Some(mut index) = regions.iter().position(|region| *region == current) else {
            self.enter_files(window, cx);
            return;
        };
        if matches!(current, Region::Location(_)) {
            self.cancel_breadcrumb_edit(cx);
        }
        // A region that cannot take the keyboard, as the trash's path or the title of a
        // search, is skipped.
        for _ in 0..count {
            index = (index + if forward { 1 } else { count - 1 }) % count;
            if self.enter_region(regions[index].clone(), window, cx) {
                break;
            }
        }
        cx.notify();
    }

    fn enter_region(
        &mut self,
        region: Region,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match region {
            Region::Sidebar => {
                self.settle_sidebar_cursor();
                window.focus(&self.regions.sidebar, cx);
            }
            Region::Settings => window.focus(&self.regions.settings, cx),
            Region::Location(pane) => {
                self.activate_pane(&pane, cx);
                window.focus(&self.focus_handle, cx);
                self.begin_breadcrumb_edit(pane, window, cx);
                return self.breadcrumb_editing;
            }
            Region::Groups(pane) => {
                self.activate_pane(&pane, cx);
                window.focus(&self.regions.groups, cx);
            }
            Region::Files(pane) => {
                self.activate_pane(&pane, cx);
                window.focus(&self.focus_handle, cx);
            }
            Region::Question(operation) => {
                self.regions.question_of = Some(operation);
                window.focus(&self.regions.question, cx);
            }
        }
        true
    }

    fn enter_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
}

#[cfg(test)]
#[path = "regions/tests/questions.rs"]
mod tests;
