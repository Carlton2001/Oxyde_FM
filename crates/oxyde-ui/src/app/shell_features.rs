use super::*;
use oxyde_core::utils::change_signal::ChangeSignal;
use std::sync::Arc;
use std::time::{Duration, Instant};

impl OxydeApp {
    pub fn on_action_ouvrir(&mut self, _: &Ouvrir, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_ouvrir(cx);
    }

    /// Shell handlers may pump Windows messages. Never invoke them while GPUI
    /// holds the App/Entity borrow for a mouse or keyboard callback.
    pub(crate) fn open_external_item(&mut self, path: String, cx: &mut Context<Self>) {
        self.pause_viewer_media_for_external_open(&path, cx);
        let source = path.clone();
        let shown = |app: &Self| {
            let pane = app.state.find_pane(&app.state.active_pane_id)?;
            let tab = pane.active_tab();
            Some((pane.id.clone(), tab.id.clone(), tab.path.clone()))
        };
        let origin = shown(self);
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                let path = oxyde_archive::commands::archive::prepare_archive_file_for_open(
                    std::path::Path::new(&path),
                )?;
                crate::platform::platform()
                    .open_item(&path.to_string_lossy())
                    .map_err(oxyde_core::models::CommandError::SystemError)
            })
            .await;
            let error = match result {
                Ok(Ok(())) => return,
                Ok(Err(oxyde_core::models::CommandError::ArchiveCache(issue))) => {
                    let _ =
                        this.update(cx, |this, cx| this.archive_cache_failed(issue, source, cx));
                    return;
                }
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            let _ = this.update(cx, |this, cx| {
                // Its listing did not tell where the link leads: to a folder, shown as such
                // where it was opened from.
                use oxyde_core::models::error::ArchiveLinkIssue;
                if ArchiveLinkIssue::from_message(&error) == Some(ArchiveLinkIssue::Folder) {
                    if let Some((pane, ..)) = origin.clone().filter(|_| shown(this) == origin) {
                        this.open_directory_item(&pane, source, false, cx);
                    }
                    return;
                }
                let archive = super::archive_password::archive_of(&source);
                let retry = source.clone();
                if this.ask_archive_password(
                    &archive,
                    &error,
                    move |this, cx| this.open_external_item(retry, cx),
                    cx,
                ) {
                    return;
                }
                this.toast(ToastKind::Error, Message::OpenItemFailed, error, 0, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_terminal(&mut self, path: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().open_terminal(&path)
            })
            .await;
            let error = match result {
                Ok(Ok(())) => return,
                Ok(Err(error)) => error,
                Err(error) => error.to_string(),
            };
            let _ = this.update(cx, |this, cx| {
                this.toast(ToastKind::Error, Message::OpenItemFailed, error, 0, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The folder selected alone, or else the folder on display.
    pub(super) fn open_terminal_for_selection(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.state.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        let selected = (tab.selected_paths.len() == 1 && tab.path != "trash://")
            .then(|| {
                tab.files
                    .iter()
                    .find(|file| file.is_dir && tab.selected_paths.contains(&file.path))
            })
            .flatten();
        let path = selected.map_or(&tab.path, |file| &file.path).clone();
        if crate::platform::platform().offers_terminal()
            && crate::components::is_terminal_folder(&path)
        {
            self.open_terminal(path, cx);
        }
    }

    pub(crate) fn open_file_item(
        &mut self,
        pane_id: &str,
        path: String,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        self.open_item_of(pane_id, path, is_dir, None, cx);
    }

    /// Opens several items at once. Programs are never run together, so files are taken
    /// apart first ([`Self::open_files_together`]).
    pub(super) fn open_file_items(
        &mut self,
        pane_id: &str,
        items: Vec<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        let mut files = Vec::new();
        let together = items.len() > 1;
        for (path, is_dir) in items {
            let files = together.then_some(&mut files);
            self.open_item_of(pane_id, path, is_dir, files, cx);
        }
        self.open_files_together(files, cx);
    }

    /// Opens one item; `together` takes the files of several that could be programs.
    fn open_item_of(
        &mut self,
        pane_id: &str,
        path: String,
        is_dir: bool,
        together: Option<&mut Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_pane(pane_id);
        if !is_dir && crate::platform::platform().is_portable_path(&path) {
            // A chooser gives paths another program opens, which a phone's files lack.
            if self.chooser.is_none() {
                self.open_portable_file(path, cx);
            }
            return;
        }
        let entry = self.file_for_action(&path, is_dir);
        // A file chooser chooses what it does not enter, archives and disk images included.
        if self.chooser_opens(&path, entry.is_dir, cx) {
            return;
        }
        let navigable_archive = entry.is_navigable_archive();
        if entry.needs_mount_for_browsing() {
            self.open_disk_image(pane_id.to_string(), path, false, cx);
        } else if is_dir || navigable_archive {
            self.open_directory_item(pane_id, path, false, cx);
        } else if entry.archive_path.is_none()
            && oxyde_core::utils::archive_volumes::old_naming_first_volume(
                &oxyde_core::utils::path_text::decode(&path),
            )
            .is_some()
        {
            self.open_old_naming_volume(pane_id, path, cx);
        } else if entry.archive_path.is_some()
            || !crate::platform::platform().runs_programs()
            // Nothing runs from the trash.
            || self
                .state
                .find_pane(pane_id)
                .is_some_and(|pane| pane.active_tab().path.starts_with("trash:"))
        {
            self.open_external_item(path, cx);
        } else if let Some(files) = together {
            files.push(path);
        } else {
            self.open_file_or_program(path, cx);
        }
    }

    /// `film.r03` opens its set from `film.rar`, as `film.part3.rar` does. Without that
    /// first volume, or past a missing one, the file goes to its application.
    fn open_old_naming_volume(&mut self, pane_id: &str, path: String, cx: &mut Context<Self>) {
        let pane = pane_id.to_string();
        let origin = self
            .state
            .find_pane(pane_id)
            .map(|pane| (pane.active_tab().id.clone(), pane.active_tab().path.clone()));
        cx.spawn(async move |this, cx| {
            let volume = oxyde_core::utils::path_text::decode(&path);
            let first = tokio::task::spawn_blocking(move || {
                oxyde_core::utils::archive_volumes::first_volume_of_old_naming(&volume)
            })
            .await
            .ok()
            .flatten();
            let _ = this.update(cx, |this, cx| match first {
                Some(first) => {
                    // The tab moved on meanwhile: the set does not replace what it shows now.
                    if this.enter_window_of_pane(&pane)
                        && this.state.find_pane(&pane).map(|pane| {
                            (pane.active_tab().id.clone(), pane.active_tab().path.clone())
                        }) == origin
                    {
                        let first = oxyde_core::utils::path_text::encode(&first);
                        this.open_directory_item(&pane, first, false, cx);
                    }
                }
                None => this.open_external_item(path, cx),
            });
        })
        .detach();
    }

    pub fn execute_ouvrir(&mut self, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        if let Some(pane) = self.state.layout.find_pane(&pane_id) {
            let tab = pane.active_tab();
            let paths: Vec<(String, bool)> = tab
                .files
                .iter()
                .filter(|entry| tab.selected_paths.contains(&entry.path))
                .map(|entry| (entry.path.clone(), entry.is_dir))
                .collect();
            if paths.len() > super::open_many::CONFIRM_ABOVE {
                self.ask_open_many(pane_id, paths, cx);
                return;
            }
            self.open_file_items(&pane_id, paths, cx);
        }
    }

    pub(crate) fn refresh_quick_access(&mut self, cx: &mut Context<Self>) {
        self.quick_access_request = self.quick_access_request.wrapping_add(1);
        let request = self.quick_access_request;
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(|| {
                let platform = crate::platform::platform();
                (
                    oxyde_fs::commands::system::get_quick_access_items(),
                    platform.cloud_sync_roots(),
                    platform.wsl_distributions(),
                )
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if this.quick_access_request != request {
                    return;
                }
                let result = result.map(|(items, roots, distributions)| {
                    let wsl_root = crate::platform::WSL_ROOT;
                    let known = this
                        .places
                        .sidebar_nodes
                        .get(wsl_root)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    if !known
                        .iter()
                        .map(|node| &node.path)
                        .eq(distributions.iter().map(|node| &node.path))
                    {
                        this.places
                            .sidebar_nodes
                            .insert(wsl_root.to_string(), distributions);
                        this.refresh_sidebars();
                        cx.notify();
                    }
                    let has_cloud_roots = !roots.is_empty();
                    if this.has_cloud_roots != has_cloud_roots {
                        this.has_cloud_roots = has_cloud_roots;
                        cx.notify();
                    }
                    let roots = if this.config.show_cloud_roots {
                        roots
                    } else {
                        Vec::new()
                    };
                    if !this
                        .places
                        .cloud_root_items
                        .iter()
                        .map(|i| (&i.path, &i.name))
                        .eq(roots.iter().map(|i| (&i.path, &i.name)))
                    {
                        this.places.cloud_root_items = roots;
                        this.refresh_sidebars();
                        cx.notify();
                    }
                    items
                });
                match result {
                    Ok(Ok(items)) => {
                        let items =
                            super::pinned_order::apply_order(items, &this.config.pinned_order);
                        if !this
                            .places
                            .pinned_items
                            .iter()
                            .map(|i| (&i.path, &i.name))
                            .eq(items.iter().map(|i| (&i.path, &i.name)))
                        {
                            this.places.pinned_items = items;
                            // A folder unpinned during a press or a reorder ends it.
                            this.drop_vanished_press(super::pinned_order::PlaceList::Pinned);
                            // Without pinned folders, their entry and its menu go.
                            if this.places.pinned_items.is_empty()
                                && this.pinned_rail_open
                                    == Some(super::pinned_order::PlaceList::Pinned)
                            {
                                this.pinned_rail_open = None;
                            }
                            this.refresh_sidebars();
                            this.refresh_system_menus(cx);
                            cx.notify();
                        }
                    }
                    Ok(Err(error)) => log::warn!("Cannot refresh quick access: {error}"),
                    Err(error) => log::warn!("Quick access worker: {error}"),
                }
            });
        })
        .detach();
    }

    pub(super) fn start_shell_features_task(&mut self, cx: &mut Context<Self>) {
        let mut presence = self.presence.follow();
        self.shell_features_task = Some(cx.spawn(async move |this, cx| {
            let revision = Arc::new(ChangeSignal::new());
            let callback_revision = revision.clone();
            let registration = tokio::task::spawn_blocking(move || {
                crate::platform::platform()
                    .quick_access()
                    .watch(callback_revision)
            })
            .await;
            let _guard = match registration {
                Ok(Ok(guard)) => guard,
                other => {
                    log::warn!(
                        "Quick access notifications unavailable: {}",
                        match other {
                            Ok(Err(e)) => e,
                            Err(e) => e.to_string(),
                            _ => unreachable!(),
                        }
                    );
                    None
                }
            };
            let mut observed = 0;
            let mut pending = None;
            // Due at once; the clock may not reach 10 s back in the first seconds after boot.
            let mut refresh = Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now);
            loop {
                let now = Instant::now();
                let current = revision.value();
                if current != observed {
                    observed = current;
                    pending = Some(now);
                }
                let due = pending.is_some_and(|changed: Instant| {
                    now.duration_since(changed) >= Duration::from_millis(350)
                });
                let period = periodic_refresh(presence.seen());
                if due || now.duration_since(refresh) >= period {
                    pending = None;
                    refresh = now;
                    if this
                        .update(cx, |this, cx| {
                            this.refresh_quick_access(cx);
                            this.check_favorites(cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                // Woken by a change, by a window seen again or no longer, or when the debounce or the periodic refresh is due.
                let now = Instant::now();
                let mut wait = period.saturating_sub(now.duration_since(refresh));
                if let Some(changed) = pending {
                    wait = wait.min(
                        Duration::from_millis(350).saturating_sub(now.duration_since(changed)),
                    );
                }
                let timer = cx.background_executor().timer(wait);
                futures::future::select(
                    std::pin::pin!(timer),
                    futures::future::select(
                        std::pin::pin!(revision.changed()),
                        std::pin::pin!(presence.changed()),
                    ),
                )
                .await;
            }
        }));
    }

    /// Space opens the selected item in the application chosen for it, or in the
    /// Viewer's own window when none is chosen or it cannot show the item.
    pub(super) fn view_with_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.network_dialog.is_some()
            || self.remote_login.is_some()
            || self.editing_view.is_some()
            || self.settings_confirmation.is_some()
            || self.network_force_confirmation.is_some()
            || self.pending_trash_delete.is_some()
            || self.file_operation_notice.is_some()
            || self.quit_confirmation.is_some()
            || self.open_many.is_some()
        {
            return;
        }
        let application = self.config.viewer_application.clone();
        let (Some(application), Some(path)) = (application, self.space_item()) else {
            self.open_viewer_window(window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let result =
                oxyde_fs::commands::system::open_in_viewer_application(application, path).await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(true) => {}
                Ok(false) => this.open_viewer_window(window, cx),
                Err(error) => this.toast(
                    ToastKind::Error,
                    Message::ViewerApplicationFailed,
                    error,
                    0,
                    cx,
                ),
            });
        })
        .detach();
    }

    /// The item an application chosen for Space receives: the selected one under the
    /// keyboard cursor, else the selection's anchor or first item, as the Viewer shows.
    /// None in the trash, whose items only the Viewer opens.
    fn space_item(&self) -> Option<String> {
        let tab = self
            .state
            .find_pane(&self.state.active_pane_id)?
            .active_tab();
        if tab.path == "trash://" {
            return None;
        }
        tab.keyboard_cursor
            .iter()
            .chain(&tab.selection_anchor)
            .find(|path| tab.selected_paths.contains(*path))
            .cloned()
            .or_else(|| {
                tab.cached_filtered_files
                    .iter()
                    .find(|file| tab.selected_paths.contains(&file.path))
                    .map(|file| file.path.clone())
            })
    }

    /// Asks for an application to add for Space, starting beside the current choice or
    /// the last one added; the one chosen gets Space.
    pub(crate) fn choose_viewer_application(&mut self, window: &Window, cx: &mut Context<Self>) {
        use crate::platform::{FileTypeFilter, FileTypePattern};
        use oxyde_core::utils::path_text;
        self.close_settings_list();
        cx.notify();
        let start = self
            .config
            .viewer_application
            .clone()
            .or_else(|| self.config.viewer_applications.last().cloned())
            .map(|application| path_text::decode(&application))
            .and_then(|application| application.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(applications_folder);
        let i18n = cx.i18n();
        let title = i18n.text(Message::SettingsSpaceViewerTitle).to_string();
        let accept = i18n.text(Message::SettingsSpaceViewerAccept).to_string();
        // Linux programs carry no extension to filter on.
        let filters = if cfg!(target_os = "windows") {
            vec![FileTypeFilter {
                name: i18n.text(Message::SettingsSpaceViewerFilter).to_string(),
                patterns: vec![FileTypePattern::Glob("*.exe".into())],
            }]
        } else {
            Vec::new()
        };
        self.choose_file(
            title,
            accept,
            start,
            filters,
            window,
            cx,
            |this, path, cx| this.add_viewer_application(path_text::encode(&path), cx),
        );
    }

    /// Adds the application typed in the settings once it is found on disk, clearing the
    /// field; a path naming no file marks the field instead.
    pub(crate) fn add_typed_viewer_application(
        &mut self,
        input: Entity<crate::components::input::TextInput>,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).content().to_string();
        if text.trim().is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = oxyde_fs::commands::system::typed_viewer_application(text).await;
            let _ = this.update(cx, |this, cx| {
                input.update(cx, |input, cx| match &found {
                    Some(_) => input.set_content(String::new(), cx),
                    None => input.mark_invalid(cx),
                });
                match found {
                    Some(application) => this.add_viewer_application(application, cx),
                    None => {
                        this.viewer_application_shake =
                            this.viewer_application_shake.wrapping_add(1);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Looks again for the quick previewers installed, which may have changed since: one
    /// uninstalled leaves the list, and Space with it.
    pub(crate) fn find_installed_viewer_applications(&mut self, cx: &mut Context<Self>) {
        let chosen = self.config.viewer_application.clone();
        cx.spawn(async move |this, cx| {
            use oxyde_fs::commands::system;
            let installed = system::installed_viewer_applications().await;
            let chosen_exists = match chosen {
                Some(chosen) => system::viewer_application_exists(chosen).await,
                None => true,
            };
            let _ = this.update(cx, |this, cx| {
                if this
                    .config
                    .follow_installed_viewer_applications(&installed, chosen_exists)
                {
                    this.save_preferences(cx);
                }
                this.installed_viewer_applications = installed;
                cx.notify();
            });
        })
        .detach();
    }

    /// The previewers found installed, offered first and never removed by hand.
    pub(crate) fn installed_viewer_applications(&self) -> &[String] {
        &self.installed_viewer_applications
    }

    /// The applications the user added, removable, after the previewers found.
    pub(crate) fn added_viewer_applications(&self) -> Vec<String> {
        self.config
            .added_viewer_applications(&self.installed_viewer_applications)
    }

    /// Whether Space opens items in the Viewer's own window.
    pub(crate) fn viewer_application_is_own(&self) -> bool {
        self.config.viewer_application.is_none()
    }

    /// Whether Space opens items in `application`.
    pub(crate) fn is_viewer_application(&self, application: &str) -> bool {
        self.config.is_viewer_application(application)
    }

    /// None gives Space back to the Viewer's own window.
    pub(crate) fn set_viewer_application(
        &mut self,
        application: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.config.viewer_application != application {
            self.config.viewer_application = application;
            self.save_preferences(cx);
        }
        cx.notify();
    }

    pub(crate) fn add_viewer_application(&mut self, application: String, cx: &mut Context<Self>) {
        self.config
            .add_viewer_application(application, &self.installed_viewer_applications);
        self.save_preferences(cx);
        cx.notify();
    }

    pub(crate) fn remove_viewer_application(&mut self, application: &str, cx: &mut Context<Self>) {
        self.config.remove_viewer_application(application);
        self.save_preferences(cx);
        cx.notify();
    }

    /// Space, unmodified, on a selection of the file list.
    pub(super) fn space_views(&self, key: &Keystroke) -> bool {
        if !self.context_menus.is_empty() {
            return false;
        }
        key.key == "space"
            && !key.modifiers.modified()
            && self
                .state
                .find_pane(&self.state.active_pane_id)
                .is_some_and(|pane| !pane.active_tab().selected_paths.is_empty())
    }
}

/// How often the quick access, the cloud folders and the WSL distributions are read again:
/// at a slow pace while no window shows them.
fn periodic_refresh(seen: bool) -> Duration {
    if seen {
        super::main_windows::presence::FRESH
    } else {
        Duration::from_secs(60)
    }
}

/// Where the chooser for Space's application starts without a choice yet.
fn applications_folder() -> std::path::PathBuf {
    if cfg!(target_os = "windows") {
        std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "C:\\".into())
    } else {
        "/usr/bin".into()
    }
}
