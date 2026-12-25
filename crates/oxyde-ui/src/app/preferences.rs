use super::OxydeApp;
use crate::i18n::{I18n, I18nContext, Language, Message};
use crate::theme::{ColorVision, CustomTheme, OxydeTheme, ThemeChoice};
use gpui::{Context, Window};
use oxyde_config::models::{AppConfig, ConfigManager};
use std::sync::Mutex;

/// Generation of the last snapshot on disk; an older one is never written over it.
static WRITTEN_GENERATION: Mutex<u64> = Mutex::new(0);

fn write_snapshot(
    path: &std::path::Path,
    snapshot: &AppConfig,
    generation: u64,
) -> Result<(), oxyde_core::models::CommandError> {
    let mut written = WRITTEN_GENERATION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *written >= generation {
        return Ok(());
    }
    ConfigManager::write_to_path(path, snapshot)?;
    *written = generation;
    Ok(())
}

impl OxydeApp {
    pub(crate) fn default_turbo_mode(&self) -> bool {
        self.config.default_turbo_mode
    }

    pub(crate) fn toggle_default_turbo(&mut self, cx: &mut Context<Self>) {
        self.config.default_turbo_mode = !self.config.default_turbo_mode;
        oxyde_archive::commands::io::set_folder_size_turbo(self.config.default_turbo_mode);
        self.save_preferences(cx);
    }

    pub(crate) fn search_limit(&self) -> u32 {
        oxyde_config::models::preferences::normalized_search_limit(self.config.search_limit)
    }

    pub(crate) fn reset_search_limit(&mut self, cx: &mut Context<Self>) {
        self.config.search_limit = oxyde_config::models::AppConfig::default().search_limit;
        self.save_preferences(cx);
        cx.notify();
    }

    pub(crate) fn step_search_limit(&mut self, increase: bool, cx: &mut Context<Self>) {
        self.config.search_limit = oxyde_config::models::preferences::stepped_search_limit(
            self.config.search_limit,
            increase,
        );
        self.save_preferences(cx);
    }

    /// Whether this window shows its settings' pane.
    pub(crate) fn settings_open(&self) -> bool {
        self.state.settings_tab_id().is_some()
    }

    /// The title bar's button opens the settings in a pane at the left of the panes,
    /// as wide as their widest row, or closes it.
    pub(crate) fn toggle_settings(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        self.context_menus.clear();
        self.close_settings_list();
        let pane = self
            .state
            .settings_tab_id()
            .and_then(|tab| self.state.pane_of_tab(&tab));
        if let Some(pane) = pane {
            self.close_tab(&pane, 0, cx);
            return;
        }
        let width = crate::components::settings::settings_width(window, cx);
        self.state
            .add_settings(width.as_f32() / self.list_width.max(1.0));
        self.refresh_folder_handler(cx);
        self.refresh_file_chooser_setting(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    /// Unfolds a settings row's choices, folding the row unfolded before, or folds it.
    pub(crate) fn toggle_settings_picker(
        &mut self,
        kind: crate::components::settings::SettingsPicker,
        cx: &mut Context<Self>,
    ) {
        use crate::components::settings::SettingsPicker;
        self.close_settings_list();
        self.settings_picker = (self.settings_picker != Some(kind)).then_some(kind);
        if self.settings_picker == Some(SettingsPicker::SpaceViewer) {
            self.find_installed_viewer_applications(cx);
        }
    }

    /// Closes the list of archive formats the settings may hold open.
    pub(crate) fn close_settings_list(&mut self) {
        self.archive_format_bounds = None;
    }

    pub(crate) fn open_settings_confirmation(
        &mut self,
        action: super::SettingsDataAction,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if action == super::SettingsDataAction::ClearCache && self.clearing_cache {
            return;
        }
        self.finish_pointer_drag(cx);
        self.close_settings_list();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.settings_confirmation = Some(super::SettingsDataConfirmation {
            action,
            focus,
            confirm_focus: cx.focus_handle(),
        });
        cx.notify();
    }

    pub(crate) fn resolve_settings_confirmation(
        &mut self,
        confirm: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(confirmation) = self.settings_confirmation.take() else {
            return;
        };
        window.focus(&self.focus_handle, cx);
        if confirm {
            match confirmation.action {
                super::SettingsDataAction::ClearCache => self.clear_cache(cx),
                super::SettingsDataAction::ResetPreferences => self.reset_preferences(window, cx),
            }
        }
        cx.notify();
    }

    pub(crate) fn clear_cache(&mut self, cx: &mut Context<Self>) {
        if self.clearing_cache {
            return;
        }
        self.clearing_cache = true;
        crate::audio_covers::clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { oxyde_fs::commands::system::clear_app_cache() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.clearing_cache = false;
                this.toast(
                    if result.is_ok() {
                        super::ToastKind::Success
                    } else {
                        super::ToastKind::Error
                    },
                    if result.is_ok() {
                        Message::SettingsCacheCleared
                    } else {
                        Message::SettingsCacheError
                    },
                    String::new(),
                    0,
                    cx,
                );
                if let Err(error) = result {
                    log::warn!("Cache cleanup failed: {error}");
                }
                // The grid thumbnails are all dropped at once; per file, only the icons and the
                // tooltip previews remain, without scanning the thumbnails again for each.
                crate::components::file_list::clear_grid_thumbnails(cx);
                crate::components::icons::reset_folder_images(cx);
                let workspaces: Vec<_> = this.workspaces().map(|state| &state.layout).collect();
                for layout in workspaces {
                    layout.visit_panes(&mut |pane| {
                        for tab in &pane.tabs {
                            for file in tab.files.iter() {
                                crate::components::icons::invalidate_file_icon_assets(
                                    &file.path, cx,
                                );
                                crate::components::tooltip::invalidate_media_preview(
                                    &file.path, cx,
                                );
                            }
                        }
                    });
                }
                cx.refresh_windows();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn reset_preferences(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.preferences_load_failed {
            self.settings_error = Some(Message::SettingsLoadError);
            cx.notify();
            return;
        }
        self.config.reset_preferences();
        oxyde_archive::commands::io::set_folder_size_turbo(self.config.default_turbo_mode);
        self.refresh_quick_access(cx);
        self.show_hidden = self.config.show_hidden;
        self.show_system = self.config.show_system;
        self.show_media_previews = self.config.show_previews;
        self.show_grid_thumbnails = self.config.show_grid_thumbnails;
        self.sidebar_follow_path = None;
        self.sidebar_follow_task = None;
        self.finish_pointer_drag(cx);
        for state in self.workspaces_mut() {
            state.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    tab.group_mode = crate::date_groups::GroupMode::None;
                    tab.collapsed_groups.clear();
                }
            });
        }
        self.set_theme(ThemeChoice::default(), cx);
        self.set_language(Language::default(), cx);
        cx.set_global(crate::format::DateFormatPreference(
            crate::format::DateFormat::default(),
        ));
        crate::scale::set_reference(self.config.ui_rem_size);
        window.set_rem_size(gpui::px(self.config.ui_rem_size as f32));
        self.context_menus.clear();
        self.breadcrumb_menu = None;
        self.refresh_all_tabs(cx);
        self.save_workspace(cx);
        self.toast(
            super::ToastKind::Success,
            Message::SettingsPreferencesReset,
            String::new(),
            0,
            cx,
        );
        // Resolve the regional default away from the UI thread.
        cx.spawn(async move |this, cx| {
            let format = cx
                .background_executor()
                .spawn(async {
                    crate::format::DateFormat::for_locale(
                        &crate::platform::platform()
                            .regional_locale()
                            .unwrap_or_default(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.config.date_format.is_empty() {
                    this.set_date_format(format, cx);
                }
            });
        })
        .detach();
        cx.refresh_windows();
        cx.notify();
    }

    pub(crate) fn follows_active_path(&self) -> bool {
        self.config.sync_sidebar_with_path
    }
    pub(crate) fn toggle_path_tracking(&mut self, cx: &mut Context<Self>) {
        self.config.sync_sidebar_with_path = !self.config.sync_sidebar_with_path;
        self.sidebar_follow_path = None;
        self.sidebar_follow_task = None;
        self.save_preferences(cx);
    }
    pub(crate) fn show_checkboxes(&self) -> bool {
        self.config.show_checkboxes
    }
    pub(crate) fn toggle_checkboxes(&mut self, cx: &mut Context<Self>) {
        self.config.show_checkboxes = !self.config.show_checkboxes;
        self.save_preferences(cx);
    }
    pub(crate) fn show_action_bar(&self) -> bool {
        self.config.show_action_bar
    }
    pub(crate) fn toggle_action_bar(&mut self, cx: &mut Context<Self>) {
        self.config.show_action_bar = !self.config.show_action_bar;
        self.save_preferences(cx);
        cx.notify();
    }
    pub(crate) fn action_bar_size(&self) -> super::action_bar::ActionBarSize {
        super::action_bar::ActionBarSize::from_config(self.config.action_bar_size)
    }
    pub(crate) fn set_action_bar_size(
        &mut self,
        size: super::action_bar::ActionBarSize,
        cx: &mut Context<Self>,
    ) {
        self.config.action_bar_size = size.to_config();
        self.save_preferences(cx);
        cx.notify();
    }
    /// The column exists only where files carry Unix permissions.
    pub(crate) fn show_permissions_column(&self) -> bool {
        cfg!(unix) && self.config.show_permissions_column
    }
    pub(crate) fn toggle_permissions_column(&mut self, cx: &mut Context<Self>) {
        self.config.show_permissions_column = !self.config.show_permissions_column;
        self.save_preferences(cx);
        cx.notify();
    }
    pub(crate) fn use_system_icons(&self) -> bool {
        self.config.use_system_icons
    }
    pub(crate) fn toggle_system_icons(&mut self, cx: &mut Context<Self>) {
        self.config.use_system_icons = !self.config.use_system_icons;
        self.save_preferences(cx);
    }

    pub(crate) fn ui_rem_size(&self) -> u32 {
        crate::scale::normalized_reference(self.config.ui_rem_size)
    }
    pub(crate) fn set_ui_rem_size(
        &mut self,
        value: u32,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let value = crate::scale::normalized_reference(value);
        if self.config.ui_rem_size == value {
            return;
        }
        self.config.ui_rem_size = value;
        crate::scale::set_reference(value);
        window.set_rem_size(gpui::px(value as f32));
        // Pointer drag snapshots belong to the previous layout geometry.
        self.finish_pointer_drag(cx);
        self.context_menus.clear();
        self.breadcrumb_menu = None;
        self.save_preferences(cx);
        cx.refresh_windows();
    }
    /// A folder given by the desktop opens alone, as in a new Nautilus window.
    pub fn show_only_locations(&mut self, locations: &[String]) {
        if locations.is_empty() {
            return;
        }
        self.state.show_only(locations);
        self.keeps_saved_workspace = true;
    }
    /// Saves every main window's tabs, sidebar and place (`main_windows::session`).
    pub(crate) fn save_workspace(&mut self, cx: &mut Context<Self>) {
        if self.preferences_load_failed || self.keeps_saved_workspace || self.session_final {
            return;
        }
        match serde_json::to_value(self.saved_session()) {
            Ok(session) => {
                self.config.session = Some(session);
                // Read once, into the session: no longer written.
                self.config.workspace_state = None;
                self.config.window_placement = None;
                self.save_preferences(cx);
            }
            Err(error) => log::warn!("Cannot serialize the session: {error:?}"),
        }
    }

    pub(crate) fn compression_quality(&self, format: &str) -> &str {
        match format {
            "7z" => &self.config.seven_zip_quality,
            "zst" => &self.config.zstd_quality,
            "gz" => &self.config.gzip_quality,
            "xz" => &self.config.xz_quality,
            "bz2" => &self.config.bzip2_quality,
            _ => &self.config.zip_quality,
        }
    }
    pub(crate) fn set_compression_quality(
        &mut self,
        format: &str,
        quality: &str,
        cx: &mut Context<Self>,
    ) {
        let field = match format {
            "7z" => &mut self.config.seven_zip_quality,
            "zst" => &mut self.config.zstd_quality,
            "gz" => &mut self.config.gzip_quality,
            "xz" => &mut self.config.xz_quality,
            "bz2" => &mut self.config.bzip2_quality,
            _ => &mut self.config.zip_quality,
        };
        *field = quality.into();
        self.save_preferences(cx);
        cx.notify();
    }

    pub(crate) fn set_theme(&mut self, theme: ThemeChoice, cx: &mut Context<Self>) {
        if self.theme_choice == theme {
            return;
        }
        self.theme_choice = theme;
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    /// Show the saved selection again, after a preview.
    pub(crate) fn apply_theme(&mut self, cx: &mut Context<Self>) {
        cx.set_global(OxydeTheme::for_choice(
            &self.theme_choice,
            &self.config.custom_themes,
            self.color_vision(),
        ));
        cx.refresh_windows();
    }

    /// Draw every window with an unsaved theme, as the theme editor changes it.
    pub(crate) fn preview_theme(&mut self, theme: OxydeTheme, cx: &mut Context<Self>) {
        cx.set_global(theme);
        cx.refresh_windows();
    }

    pub(crate) fn color_vision(&self) -> ColorVision {
        ColorVision::from_id(&self.config.color_vision)
    }

    /// Recolors every theme, the one being edited included.
    pub(crate) fn set_color_vision(&mut self, vision: ColorVision, cx: &mut Context<Self>) {
        if self.color_vision() == vision {
            return;
        }
        self.config.color_vision = vision.as_str().into();
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    pub(crate) fn custom_themes(&self) -> &[CustomTheme] {
        &self.config.custom_themes
    }

    /// Add or replace a user theme and select it.
    pub(crate) fn save_custom_theme(&mut self, theme: CustomTheme, cx: &mut Context<Self>) {
        let id = theme.id.clone();
        match self
            .config
            .custom_themes
            .iter_mut()
            .find(|saved| saved.id == id)
        {
            Some(saved) => *saved = theme,
            None => self.config.custom_themes.push(theme),
        }
        self.theme_choice = ThemeChoice::Custom(id);
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    /// A deleted theme in use gives way to the built-in theme it started from.
    pub(crate) fn delete_custom_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self
            .config
            .custom_themes
            .iter()
            .position(|theme| theme.id == id)
        else {
            return;
        };
        let removed = self.config.custom_themes.remove(index);
        if self.theme_choice == ThemeChoice::Custom(removed.id.clone()) {
            self.theme_choice = ThemeChoice::Builtin(removed.base());
        }
        self.apply_theme(cx);
        self.save_preferences(cx);
    }

    pub(crate) fn set_date_format(
        &mut self,
        format: crate::format::DateFormat,
        cx: &mut Context<Self>,
    ) {
        self.config.date_format = format.as_str().into();
        cx.set_global(crate::format::DateFormatPreference(format));
        self.save_preferences(cx);
        cx.refresh_windows();
    }
    pub(crate) fn toggle_network(&mut self, cx: &mut Context<Self>) {
        self.config.show_network = !self.config.show_network;
        self.save_preferences(cx);
    }
    pub(crate) fn toggle_cloud_roots(&mut self, cx: &mut Context<Self>) {
        self.config.show_cloud_roots = !self.config.show_cloud_roots;
        self.save_preferences(cx);
        if !self.config.show_cloud_roots {
            self.places.cloud_root_items.clear();
            self.refresh_sidebars();
        }
        self.refresh_quick_access(cx);
    }
    pub(crate) fn show_cloud_roots(&self) -> bool {
        self.config.show_cloud_roots
    }

    pub(crate) fn show_network(&self) -> bool {
        self.config.show_network
    }

    pub(crate) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        if self.language == language {
            return;
        }
        self.language = language;
        cx.set_global(I18n::for_language(language));
        // The taskbar menu speaks the new language too.
        self.refresh_system_menus(cx);
        // A volume's field shows the system's name for it, not a generic placeholder.
        if (self.editing_path.is_some() && self.volume_rename.is_none()) || self.breadcrumb_editing
        {
            if let Some(input) = self.editing_view.clone() {
                let placeholder = cx.i18n().text(if self.breadcrumb_editing {
                    Message::PathPlaceholder
                } else {
                    Message::RenameNamePlaceholder
                });
                input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
            }
        }
        // Menus contain snapshots of labels; recreate them on the next opening.
        let mut inputs = Vec::new();
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                for tab in &pane.tabs {
                    let query = tab.search_input.as_ref().filter(|_| !tab.is_duplicates());
                    inputs.extend(query.cloned().map(|input| (input, Message::QuickSearch)));
                    let filter = tab.results_field().cloned();
                    inputs.extend(filter.map(|input| (input, Message::ResultsFilter)));
                }
            });
        }
        for (input, placeholder) in inputs {
            let placeholder = cx.i18n().text(placeholder);
            input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        }
        self.context_menus.clear();
        cx.refresh_windows();
        self.save_preferences(cx);
    }

    /// Width of the operations window's list, in rems, as last dragged.
    pub(crate) fn operations_list_width(&self) -> Option<f32> {
        self.config.operations_list_width
    }

    pub(crate) fn set_operations_list_width(&mut self, width: Option<f32>, cx: &mut Context<Self>) {
        if self.config.operations_list_width != width {
            self.config.operations_list_width = width;
            self.save_preferences(cx);
        }
    }

    pub fn save_preferences(&mut self, cx: &mut Context<Self>) {
        if self.preferences_load_failed {
            self.settings_error = Some(Message::SettingsLoadError);
            cx.notify();
            return;
        }
        let Some(path) = self.config_path.clone() else {
            return;
        };
        self.config.theme = self.theme_choice.to_config();
        self.config.language = self.language.as_str().into();
        self.config.show_hidden = self.show_hidden;
        self.config.show_system = self.show_system;
        self.config.show_previews = self.show_media_previews;
        self.config.show_grid_thumbnails = self.show_grid_thumbnails;
        let snapshot = self.config.clone();
        self.settings_error = None;
        self.preferences_save_generation += 1;
        let generation = self.preferences_save_generation;
        log::info!("preferences save queued; generation={generation}");
        // Chaining guarantees that an older write can never overwrite a newer
        // choice. on_app_quit also awaits the tail of this chain.
        let previous = self.preferences_save_task.take();
        self.preferences_save_task = Some(cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            // A newer save is queued behind this one with a newer snapshot: a burst of
            // changes (wheel notches, pane widths) then costs one write, not one each.
            if this
                .read_with(cx, |this, _| this.preferences_save_generation != generation)
                .unwrap_or(false)
            {
                return;
            }
            log::info!("preferences write started; generation={generation}");
            let result = cx
                .background_executor()
                .spawn(async move { write_snapshot(&path, &snapshot, generation) })
                .await;
            log::info!(
                "preferences write finished; generation={generation}; success={}",
                result.is_ok()
            );
            if let Err(error) = &result {
                log::warn!("Cannot save preferences: {error:?}");
            }
            let _ = this.update(cx, |this, cx| {
                if this.preferences_save_generation == generation {
                    this.settings_error = result.err().map(|_| Message::SettingsSaveError);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Takes over the queued save chain at quit; see `shutdown::begin_preferences_write`.
    pub(crate) fn final_preferences_write(&mut self) -> Option<super::shutdown::Cleanup> {
        // Dropping the chain cancels it; an older write still running is ordered by generation.
        drop(self.preferences_save_task.take()?);
        let path = self.config_path.clone()?;
        let snapshot = self.config.clone();
        let generation = self.preferences_save_generation;
        Some(super::shutdown::begin_preferences_write(move || {
            let result = write_snapshot(&path, &snapshot, generation);
            log::info!(
                "final preferences write finished; generation={generation}; success={}",
                result.is_ok()
            );
            if let Err(error) = result {
                log::warn!("Cannot save preferences: {error:?}");
            }
        }))
    }

    pub(crate) fn flush_window_geometry(&mut self, cx: &mut Context<Self>) {
        if self.window_geometry_save_task.take().is_some() {
            self.save_workspace(cx);
            self.save_preferences(cx);
        }
    }

    /// Follows a main window that just opened; `fields` for any but the first.
    pub(crate) fn observe_main_window(
        &mut self,
        window: &mut Window,
        fields: Option<super::main_windows::WindowFields>,
        chooser: bool,
        cx: &mut Context<Self>,
    ) {
        let id = window.window_handle().window_id();
        let opened = fields.is_some();
        self.add_main_window(window.window_handle(), fields, chooser, cx);
        if opened {
            self.state.refresh_sidebar(&self.places);
            self.request_shown_tabs(cx);
            self.reconcile_watchers(cx);
        }
        let activation = cx.observe_window_activation(window, |app, window, _| {
            if window.is_window_active() {
                app.main_window_activated(window.window_handle().window_id());
            }
        });
        self.follow_main_window(id, activation);
        // Removed while still listed, the window went without Oxyde closing it, which
        // forgets a window first: Windows destroys a file chooser with its owner.
        let app = cx.entity().downgrade();
        let lost = cx.on_window_closed(move |cx, closed| {
            if let Some(app) = app.upgrade().filter(|_| closed == id) {
                super::main_windows::lifecycle::lost(&app, id, cx);
            }
        });
        self.follow_main_window(id, lost);
        #[cfg(target_os = "windows")]
        {
            let activation = cx.observe_window_activation(window, |app, window, cx| {
                app.promote_file_drag(window, cx)
            });
            self.follow_main_window(id, activation);
        }
        let subscription = cx.observe_window_bounds(window, |this, window, cx| {
            if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
                if let Err(error) =
                    crate::platform::platform().follow_fixed_dialog_owner(handle.as_raw())
                {
                    log::debug!("Cannot recenter fixed dialogs: {error}");
                }
            }
            // A file chooser's place is kept when it closes, not with the session.
            if this.chooser.is_some() {
                return;
            }
            let Some(placement) = crate::window_geometry::capture(window) else {
                return;
            };
            if this.window_placement == Some(placement) {
                return;
            }
            this.window_placement = Some(placement);
            this.window_geometry_save_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.window_geometry_save_task = None;
                    this.save_workspace(cx);
                });
            }));
        });
        self.follow_main_window(id, subscription);
        // A field that goes away focused (the address bar after Enter) left nothing focused,
        // and the files' keys waited for a click on the title bar: as Zed's workspace, the
        // window takes the focus back.
        let refocus = cx.on_focus_lost(window, |this, window, cx| {
            window.focus(&this.focus_handle, cx)
        });
        self.follow_main_window(id, refocus);
    }
}

#[cfg(test)]
#[path = "preferences/tests/writes.rs"]
mod tests;
