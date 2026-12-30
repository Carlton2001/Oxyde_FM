use super::{OxydeApp, Renommer};
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_fs::commands::administered;

impl OxydeApp {
    pub(crate) fn rename_context_item(
        &mut self,
        path: String,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_rename(path, is_dir, false, window, cx);
    }

    pub fn on_action_renommer(
        &mut self,
        _: &Renommer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.execute_renommer(window, cx);
    }

    pub fn execute_renommer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .state
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|p| p.active_tab().selected_paths.len() > 1)
        {
            self.batch_rename_selection(window, cx);
            return;
        }
        let pane_id = self.state.active_pane_id.clone();
        let selected = self.state.layout.find_pane(&pane_id).and_then(|pane| {
            let tab = pane.active_tab();
            // The entry the list outlines. A grid shows the same order.
            let rows = crate::date_groups::display_rows(
                tab.filtered_files(),
                tab.grouping(),
                &tab.collapsed_groups,
                1,
            );
            tab.action_target(&rows).map(|path| {
                let is_dir = tab
                    .files
                    .iter()
                    .any(|file| file.path == path && file.is_dir);
                (path, is_dir)
            })
        });
        if let Some((path, is_dir)) = selected {
            self.begin_rename(path, is_dir, false, window, cx);
        }
    }

    pub(crate) fn handle_slow_rename_click(
        &mut self,
        path: String,
        is_dir: bool,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ClickEvent::Mouse(event) = event else {
            return;
        };
        if self.suppress_item_selection_click
            || event.down.click_count != 1
            || event.down.modifiers != Modifiers::default()
            || event.up.modifiers != Modifiers::default()
        {
            self.rename_click_candidate = None;
            return;
        }
        let now = std::time::Instant::now();
        let previous = self.rename_click_candidate.take();
        let is_same_selected_item = self
            .state
            .layout
            .find_pane(&self.state.active_pane_id)
            .map(|pane| {
                let selected = &pane.active_tab().selected_paths;
                selected.len() == 1 && selected.contains(&path)
            })
            .unwrap_or(false);
        let is_slow_second_click = previous
            .as_ref()
            .map(|(previous_path, previous_at)| {
                previous_path == &path
                    && now.duration_since(*previous_at) >= std::time::Duration::from_millis(250)
                    && now.duration_since(*previous_at) <= std::time::Duration::from_secs(2)
            })
            .unwrap_or(false);

        if self.inline_rename || self.editing_path.is_some() {
            return;
        }

        if is_same_selected_item && is_slow_second_click {
            self.begin_rename(path, is_dir, true, window, cx);
        } else if is_same_selected_item {
            self.rename_click_candidate = Some((path, now));
        }
    }

    /// The trash and the network list hold no folder where a name can be changed or created.
    pub(super) fn location_is_virtual(path: &str) -> bool {
        matches!(path, "trash://" | "__network_vincinity__")
    }

    fn active_location_is_virtual(&self) -> bool {
        self.state
            .layout
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|pane| Self::location_is_virtual(&pane.active_tab().path))
    }

    pub(super) fn begin_rename(
        &mut self,
        path: String,
        is_dir: bool,
        inline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_rename_with_extension(path, is_dir, inline, None, window, cx);
    }

    pub(super) fn begin_rename_with_extension(
        &mut self,
        path: String,
        is_dir: bool,
        inline: bool,
        extension: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_location_is_virtual()
            || self.refuses_changes(&self.state.active_pane_id, &path)
        {
            return;
        }
        // A name that is not UTF-8 is edited with U+FFFD, as GLib offers it.
        let initial_name = std::path::Path::new(&path)
            .file_name()
            .and_then(|name| name.to_str())
            .map(oxyde_core::utils::path_text::display)
            .unwrap_or_default();
        let selected_len = initial_selection_len(&initial_name, is_dir, extension);
        let placeholder = cx.i18n().text(Message::RenameNamePlaceholder);
        self.open_name_field(
            path,
            is_dir,
            initial_name,
            0..selected_len,
            inline,
            placeholder,
            window,
            cx,
        );
    }

    /// Edits `initial_name`, `selection` selected, in the rename dialog or in place:
    /// the field files and volumes are renamed with.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_name_field(
        &mut self,
        path: String,
        is_dir: bool,
        initial_name: String,
        selection: std::ops::Range<usize>,
        inline: bool,
        placeholder: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Rename and breadcrumb editing share the same input entity.
        if self.breadcrumb_editing {
            self.cancel_breadcrumb_edit(cx);
        }
        let initial_selection = Some(selection);

        let Some(handle) = self.handle.clone() else {
            return;
        };

        self.volume_rename = None;
        self.archive_creation = None;
        self.archive_protection = None;
        self.rename_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.rename_cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.rename_generation = next_generation();
        self.rename_pending = false;
        self.rename_consent = Default::default();
        self.rename_click_candidate = None;
        self.keep_administrator_for(Some(&path));
        self.editing_path = Some(path);
        self.editing_is_dir = is_dir;
        self.editing_text = initial_name.clone();
        self.rename_error = None;
        self.inline_rename = inline;

        let view = cx.new(|cx| {
            TextInput::new(
                cx,
                placeholder,
                initial_name,
                {
                    let handle = handle.clone();
                    move |text, _window, cx| {
                        handle.update(cx, |this, cx| {
                            this.editing_text = text.to_string();
                            this.rename_error = None;
                            this.rename_consent = Default::default();
                            cx.notify();
                        });
                    }
                },
                {
                    let handle = handle.clone();
                    move |window, cx| {
                        handle.update(cx, |this, cx| {
                            if this.leaves_declined_rename(window) {
                                this.cancel_rename(cx);
                            } else {
                                this.submit_rename(cx);
                            }
                        });
                    }
                },
                {
                    let handle = handle.clone();
                    move |_window, cx| {
                        handle.update(cx, |this, cx| this.cancel_rename(cx));
                    }
                },
                {
                    let handle = handle.clone();
                    move |input, has_selection, position, window, cx| {
                        handle.update(cx, |this, cx| {
                            this.open_text_context_menu(input, has_selection, position, window, cx)
                        });
                    }
                },
                TextInputOptions {
                    appearance: if inline {
                        InputAppearance::Inline
                    } else {
                        InputAppearance::Standard
                    },
                    submit_on_outside: inline,
                    initial_selection,
                    ..Default::default()
                },
                window,
            )
        });

        let focus_handle = view.read(cx).focus_handle.clone();
        self.editing_view = Some(view);
        window.focus(&focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn submit_rename(&mut self, cx: &mut Context<Self>) {
        if self.inline_rename && !self.context_menus.is_empty() {
            return;
        }
        if self.rename_pending {
            return;
        }
        let Some(path) = self.editing_path.clone() else {
            return;
        };
        if let Some(volume) = self.volume_rename.clone() {
            self.submit_volume_rename(volume, cx);
            return;
        }
        if let Some((sources, extension)) = self.archive_creation.clone() {
            let name = self.editing_text.trim();
            if name.is_empty() {
                self.rename_error = Some(Message::RenameEmptyName);
                self.rename_shake_id = self.rename_shake_id.wrapping_add(1);
                cx.notify();
                return;
            }
            // Outside Windows, as Nautilus's compression dialog: only `/` and the dot names.
            let invalid = if cfg!(target_os = "windows") {
                name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                    || name.chars().any(char::is_control)
                    || name.ends_with(['.', ' '])
            } else {
                name.contains(['/', '\0'])
            };
            if name == "." || name == ".." || invalid {
                self.rename_error = Some(Message::RenameInvalidName);
                self.rename_shake_id = self.rename_shake_id.wrapping_add(1);
                cx.notify();
                return;
            }
            let secret = match self.archive_protection_secret(&extension) {
                Ok(secret) => secret,
                Err(message) => {
                    self.rename_error = Some(message);
                    self.rename_shake_id = self.rename_shake_id.wrapping_add(1);
                    cx.notify();
                    return;
                }
            };
            let suffix = format!(".{extension}");
            let name = if name.to_lowercase().ends_with(&suffix) {
                name.to_string()
            } else {
                format!("{name}{suffix}")
            };
            let destination = std::path::Path::new(&path)
                .parent()
                .unwrap_or(std::path::Path::new(""))
                .join(name);
            // The password goes with the operation: an archive already at that name
            // keeps its own remembered password, whatever happens to this one.
            self.cancel_rename(cx);
            // The archive is the item sought: filters hiding it are cleared.
            let created = destination
                .parent()
                .and_then(|folder| self.track_created_items(&[folder], 1, true));
            self.queue_archive_operation(
                oxyde_fs::systems::file_ops::FileOpType::Compress,
                sources,
                destination,
                secret,
                created,
                cx,
            );
            return;
        }
        let current_name = std::path::Path::new(&path)
            .file_name()
            .and_then(|name| name.to_str())
            .map(oxyde_core::utils::path_text::display)
            .unwrap_or_default();
        if self.editing_text == current_name {
            self.cancel_rename(cx);
            return;
        }
        if self.editing_text.trim().is_empty() {
            self.rename_error = Some(Message::RenameEmptyName);
            self.rename_shake_id = self.rename_shake_id.wrapping_add(1);
            cx.notify();
            return;
        }
        self.rename_pending = true;
        self.execute_file_rename(path, self.editing_text.clone(), cx);
    }

    pub(crate) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.archive_creation = None;
        self.archive_protection = None;
        self.volume_rename = None;
        self.rename_generation = next_generation();
        self.editing_path = None;
        self.editing_view = None;
        self.inline_rename = false;
        self.rename_pending = false;
        self.rename_consent = Default::default();
        self.keep_administrator_for(None);
        self.rename_error = None;
        cx.notify();
    }

    /// Every tab showing the item, or browsing below it, follows its new name.
    pub(super) fn follow_rename(&mut self, old: &str, new: &str, cx: &mut Context<Self>) {
        self.follow_in_results(&[(old.to_owned(), new.to_owned())]);
        // The session's tabs too, kept while a file chooser is alone.
        for state in self.workspaces_mut() {
            state.layout.visit_panes_mut(&mut |pane| {
                let active = pane.active_tab_index;
                for (index, tab) in pane.tabs.iter_mut().enumerate() {
                    if tab.follow_renamed_item(old, new) && index == active && tab.can_list(new) {
                        tab.pending_rename_reveal = Some(new.to_owned());
                    }
                }
            });
        }
        self.reconcile_watchers(cx);
    }

    /// The name is given: its field goes.
    pub(super) fn end_rename(&mut self, cx: &mut Context<Self>) {
        self.editing_path = None;
        self.editing_view = None;
        self.inline_rename = false;
        self.rename_error = None;
        self.keep_administrator_for(None);
        self.refresh_all_tabs(cx);
        cx.notify();
    }

    pub fn execute_file_rename(
        &mut self,
        old_path: String,
        new_name: String,
        cx: &mut Context<Self>,
    ) {
        let parent = std::path::Path::new(&old_path)
            .parent()
            .unwrap_or(std::path::Path::new(""));
        let new_path = crate::paths::child_path(&parent.to_string_lossy(), &new_name);

        let Some(handle) = self.handle.clone() else {
            self.rename_pending = false;
            return;
        };
        let quality = self.archive_quality_for_path(std::path::Path::new(&old_path));
        let cancel = self.rename_cancel.clone();
        let rename_history = self.history.clone();
        let generation = self.rename_generation;
        let origin = self.reporting_window();
        let path_for_check = old_path.clone();
        let renamed_path = new_path.clone();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let runtime = tokio::runtime::Handle::current();
                let result = tokio::task::spawn_blocking(move || {
                    let result = runtime.block_on(
                        oxyde_archive::commands::io::rename_item_controlled_with_identity(
                            old_path.clone(),
                            new_path.clone(),
                            quality,
                            cancel,
                        ),
                    );
                    if let Ok(Some(identity)) = &result {
                        oxyde_archive::commands::io::record_captured_rename(
                            &rename_history,
                            &old_path,
                            &new_path,
                            *identity,
                        );
                    }
                    result.map(|_| ()).map_err(|error| {
                        if !crate::errors::rights_refused(&error) {
                            return (error, None);
                        }
                        let path = oxyde_core::utils::path_text::decode;
                        let old = path(&old_path);
                        match administered::renamable(&old, &path(&new_path)) {
                            Ok(true) => {
                                let folder = old.parent().map(administered::Place::new);
                                (error, folder.and_then(Result::ok))
                            }
                            Ok(false) => (error, None),
                            Err(refused) => (refused, None),
                        }
                    })
                })
                .await;
                handle.update(&mut cx, |this, cx| {
                    // The window it was typed in, which may not be the active one any more.
                    this.return_to_window(origin);
                    let current_attempt = this.rename_generation == generation
                        && this.editing_path.as_deref() == Some(path_for_check.as_str());
                    let recovery = match &result {
                        Ok(Err((error, _))) => this.archive_recovery_notice(&error.to_string(), cx),
                        _ => false,
                    };
                    if let Ok(Ok(())) = &result {
                        this.follow_rename(&path_for_check, &renamed_path, cx);
                    }
                    if !current_attempt {
                        return;
                    }
                    let result = match result {
                        Ok(Err((_, Some(place)))) if this.offers_administrator() => {
                            let work = super::administered::AdministeredWork::Rename {
                                old: path_for_check,
                                new: renamed_path,
                                place,
                                generation,
                            };
                            this.ask_administrator(work, origin, cx);
                            return;
                        }
                        result => result,
                    };
                    this.rename_pending = false;
                    match result {
                        Ok(Ok(())) => this.end_rename(cx),
                        Ok(Err((error, _))) => {
                            log::warn!("Rename failed: {error:?}");
                            if recovery {
                                this.editing_path = None;
                                this.editing_view = None;
                                this.inline_rename = false;
                                this.rename_error = None;
                            } else {
                                this.rename_error = Some(crate::errors::rename_message(&error));
                                this.rename_shake_id = this.rename_shake_id.wrapping_add(1);
                                // Renaming inside a protected archive rebuilds it: once
                                // unlocked, the same name is submitted again.
                                let archive = super::archive_password::archive_of(&path_for_check);
                                this.ask_archive_password(
                                    &archive,
                                    &error.to_string(),
                                    |this, cx| this.submit_rename(cx),
                                    cx,
                                );
                            }
                            cx.notify();
                        }
                        Err(error) => {
                            log::warn!("Rename task failed: {error}");
                            this.rename_error = Some(Message::RenameTaskFailed);
                            this.rename_shake_id = this.rename_shake_id.wrapping_add(1);
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn queue_created_item_rename(
        &mut self,
        tab_id: String,
        path: String,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        let parent = std::path::Path::new(&path)
            .parent()
            .map(|path| path.to_string_lossy().into_owned());
        if !self.enter_window_of_tab(&tab_id) {
            return;
        }
        let mut target = None;
        self.state.layout.visit_panes(&mut |pane| {
            if let Some((index, tab)) = pane
                .tabs
                .iter()
                .enumerate()
                .find(|(_, tab)| tab.id == tab_id)
            {
                if Some(&tab.path) == parent.as_ref() && pane.active_tab().id == tab_id {
                    target = Some((pane.id.clone(), index, tab.path.clone()));
                }
            }
        });
        let Some((pane_id, index, directory)) = target else {
            return;
        };
        self.state.active_pane_id = pane_id.clone();
        self.created_item_rename = Some((tab_id, path, is_dir));
        self.request_tab_files(&pane_id, index, directory, false, cx);
    }

    pub(super) fn prepare_created_item_rename(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((tab_id, path, is_dir)) = self.created_item_rename.clone() {
            let pane_id = self.state.active_pane_id.clone();
            let width = self
                .pane_sizes
                .get(&pane_id)
                .map(|size| size.width)
                .unwrap_or(self.list_width);
            if let Some(pane) = self.state.find_pane_mut(&pane_id) {
                let tab = pane.active_tab_mut();
                if tab.id != tab_id
                    || std::path::Path::new(&path).parent() != Some(std::path::Path::new(&tab.path))
                {
                    self.created_item_rename = None;
                    self.keep_administrator_for(None);
                } else if tab.files.iter().any(|file| file.path == path) {
                    tab.clear_column_filters();
                    tab.update_cache();
                    tab.selected_paths.clear();
                    tab.selected_paths.insert(path.clone());
                    tab.selection_anchor = Some(path.clone());
                    if let Some(index) = tab
                        .filtered_files()
                        .iter()
                        .position(|file| file.path == path)
                    {
                        let cards = tab.view_mode.cards();
                        let columns = tab.card_columns(width);
                        let file = &tab.filtered_files()[index];
                        tab.collapsed_groups
                            .remove(&crate::date_groups::group_for_file(
                                file,
                                tab.grouping(),
                                chrono::Local::now().date_naive(),
                            ));
                        let rows = crate::date_groups::display_rows(
                            tab.filtered_files(),
                            tab.grouping(),
                            &tab.collapsed_groups,
                            columns,
                        );
                        if let Some(row) = rows.iter().position(|row| matches!(row, crate::date_groups::DisplayRow::Files(indices) if indices.contains(&index))) {
                            if cards.is_some() {
                                let y = crate::date_groups::content_height(&rows[..row], cards);
                                tab.list_scroll.0.borrow().base_handle.set_offset(point(px(0.0), px(-y)));
                            } else {
                                tab.list_scroll.scroll_to_item(row, gpui::ScrollStrategy::Top);
                            }
                        }
                    }
                    self.created_item_rename = None;
                    self.begin_rename(path, is_dir, true, window, cx);
                }
            } else {
                self.created_item_rename = None;
                self.keep_administrator_for(None);
            }
        }
    }
}

/// Shows the renamed item once its listing arrives, scrolling only if it is out of view.
pub(super) fn reveal_renamed_item(tab: &mut crate::workspace::TabState, width: f32) {
    let Some(path) = tab.pending_rename_reveal.take() else {
        return;
    };
    let Some(index) = tab
        .filtered_files()
        .iter()
        .position(|file| file.path == path)
    else {
        return;
    };
    let group = crate::date_groups::group_for_file(
        &tab.filtered_files()[index],
        tab.grouping(),
        chrono::Local::now().date_naive(),
    );
    tab.collapsed_groups.remove(&group);
    let columns = tab.card_columns(width);
    let rows = crate::date_groups::display_rows(
        tab.filtered_files(),
        tab.grouping(),
        &tab.collapsed_groups,
        columns,
    );
    super::selection::scroll_row_into_view(tab, &rows, index);
}

/// Tells an attempt from any other, in every window.
fn next_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn initial_selection_len(name: &str, is_dir: bool, extension: Option<&str>) -> usize {
    if is_dir {
        return name.len();
    }
    if let Some(extension) = extension {
        if let Some(stem) = name.strip_suffix(&format!(".{extension}")) {
            return stem.len();
        }
    }
    std::path::Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::len)
        .unwrap_or(name.len())
}

#[cfg(test)]
#[path = "rename/tests/selection.rs"]
mod selection_tests;
