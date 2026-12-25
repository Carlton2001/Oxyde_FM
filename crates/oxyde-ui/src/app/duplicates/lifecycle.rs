use super::super::duplicate_tab::parse_duplicates_path;
use super::super::search::parse_search_path;
use super::super::OxydeApp;
use super::criteria::Criteria;
use super::locations::{searchable_folder, TabFolders};
use super::DuplicateWindow;
use crate::i18n::{I18nContext, Message};
use crate::workspace::TabState;
use gpui::*;
use oxyde_platform_api::models::DriveInfo;
use oxyde_search::commands::duplicates::DuplicateSearchOptions;

/// Room for the drives, the folders and the criteria side by side.
const LEAST_WIDTH: f32 = 820.0;

/// A tool window must not keep Oxyde alive after its main window closes.
pub(crate) fn close_duplicate_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<DuplicateWindow>() {
            closed |= handle
                .update(cx, |_, window, _| window.remove_window())
                .is_ok();
        }
    }
    closed
}

impl OxydeApp {
    pub(crate) fn open_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_duplicate_criteria(None, window, cx);
    }

    /// Opens the window, or brings it forward, with the folders of the open tabs listed and
    /// that of the active pane checked, unless `edited`, a search to change, has its own
    /// locations and options.
    pub(crate) fn open_duplicate_criteria(
        &mut self,
        edited: Option<(Vec<String>, DuplicateSearchOptions)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menus.clear();
        let tabs = self.tab_folders();
        for handle in cx.windows() {
            if let Some(handle) = handle.downcast::<DuplicateWindow>() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |this, window, cx| {
                        this.follow_tabs(tabs, cx);
                        if let Some(edited) = edited {
                            this.edit(edited, cx);
                        }
                        window.activate_window();
                    });
                });
                cx.notify();
                return;
            }
        }
        let owner = cx.entity().downgrade();
        let drives = self.places.drives.clone();
        let criteria = Criteria::saved(self.config.duplicate_search_options.as_ref());
        let dimensions = self
            .config
            .duplicate_search_window_size
            .as_ref()
            .and_then(|v| serde_json::from_value::<[f32; 2]>(v.clone()).ok())
            .filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.0))
            .unwrap_or([960.0, 560.0]);
        let title = cx.i18n().text(Message::ToolDuplicates);
        // GPUI draws a newly opened window before open_window returns. Its render
        // reads the owner, so creation must wait until this OxydeApp update ends.
        cx.defer(move |cx| {
            if owner.upgrade().is_none() {
                return;
            }
            // A second request in the same turn finds the window the first one opened.
            if cx
                .windows()
                .iter()
                .any(|handle| handle.downcast::<DuplicateWindow>().is_some())
            {
                return;
            }
            let result = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(crate::app::tool_geometry::restore(
                        "icons/copy.svg",
                        Bounds::new(
                            point(px(160.0), px(140.0)),
                            size(
                                px(dimensions[0]
                                    .clamp(LEAST_WIDTH, 1300.0)
                                    .max(crate::scale::logical(LEAST_WIDTH))),
                                px(dimensions[1]
                                    .clamp(400.0, 900.0)
                                    .max(crate::scale::logical(400.0))),
                            ),
                        ),
                        cx,
                    )),
                    window_min_size: Some(size(
                        px(crate::scale::logical(LEAST_WIDTH)),
                        px(crate::scale::logical(400.0)),
                    )),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| {
                        let mut view = DuplicateWindow::new(owner, drives, criteria, window, cx);
                        view.follow_tabs(tabs, cx);
                        if let Some(edited) = edited {
                            view.edit(edited, cx);
                        }
                        view
                    })
                },
            );
            if let Err(error) = result {
                log::error!("Cannot open duplicate search window: {error}");
            }
        });
        cx.notify();
    }

    /// The folders of the open tabs, in every main window.
    fn tab_folders(&self) -> TabFolders {
        let active = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab());
        let mut folders: Vec<String> = Vec::new();
        let mut add = |tab: &TabState| {
            if tab.archive_root.is_none()
                && searchable_folder(&tab.path)
                && !folders
                    .iter()
                    .any(|folder| crate::paths::paths_match(folder, &tab.path))
            {
                folders.push(tab.path.clone());
            }
        };
        if let Some(tab) = active {
            add(tab);
        }
        for state in self.workspaces() {
            state
                .layout
                .visit_panes(&mut |pane| pane.tabs.iter().for_each(&mut add));
        }
        TabFolders {
            active: active.map(searched_from).unwrap_or_default(),
            open: folders,
        }
    }
}

/// Where a search for duplicates starts from `tab`: the folder it lists, or those its own
/// search looked in. Nowhere from the trash, the network or an archive.
fn searched_from(tab: &TabState) -> Vec<String> {
    if let Some((roots, _)) = parse_duplicates_path(&tab.path) {
        return roots;
    }
    let searched = parse_search_path(&tab.path).map(|(root, _)| root);
    let folder = searched.unwrap_or_else(|| tab.path.clone());
    if tab.archive_root.is_some() || !searchable_folder(&folder) {
        return Vec::new();
    }
    vec![folder]
}

impl DuplicateWindow {
    fn new(
        owner: WeakEntity<OxydeApp>,
        drives: Vec<DriveInfo>,
        criteria: Criteria,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut locations = super::locations::Locations::default();
        for drive in &drives {
            locations.add_drive(
                drive.path.clone(),
                crate::format::drive_name(drive, cx),
                Self::disk_label(drive, cx),
                crate::components::icons::drive_icon_path(drive),
            );
        }
        crate::components::tool_window::install_icon("icons/files.svg", window);
        let closing = owner.clone();
        window.on_window_should_close(cx, move |window, cx| {
            !super::window::keeps_open(&closing, window, cx)
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let bounds_subscription = cx.observe_window_bounds(window, |this, window, cx| {
            let bounds = window.bounds();
            let dimensions = [bounds.size.width.as_f32(), bounds.size.height.as_f32()];
            this.resize_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let _ = this.owner.update(cx, |owner, cx| {
                        owner.config.duplicate_search_window_size =
                            Some(serde_json::json!(dimensions));
                        owner.save_preferences(cx);
                    });
                });
            }));
        });
        let mut subscriptions = vec![bounds_subscription];
        if let Some(main) = owner.upgrade() {
            subscriptions.push(cx.observe_release_in(&main, window, |_, _, window, _| {
                window.remove_window();
            }));
        }
        Self {
            owner,
            locations,
            followed: Vec::new(),
            criteria,
            // The window's Tab follows GPUI's order: only such handles are stops.
            locations_focus: cx.focus_handle().tab_stop(true),
            location_cursor: 0,
            shown_location: Default::default(),
            option_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            footer_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            scrollbar_origins: Default::default(),
            grab_offset: 0.0,
            scroll_drag: None,
            sources_scroll: ScrollHandle::new(),
            focus,
            _subscriptions: subscriptions,
            resize_task: None,
        }
    }

    /// Shows the criteria of a search to change.
    fn edit(
        &mut self,
        (roots, options): (Vec<String>, DuplicateSearchOptions),
        cx: &mut Context<Self>,
    ) {
        self.check_only(roots);
        self.criteria = options.into();
        cx.notify();
    }

    fn disk_label(d: &DriveInfo, cx: &App) -> String {
        if d.drive_type == "remote" {
            return cx.i18n().text(Message::SidebarNetwork).to_string();
        }
        // Linux names the disk by its device, `nvme1n1`, as `lsblk` lists it.
        let physical = crate::format::physical_disk(d, cx.i18n())
            .map(|disk| disk.trim_start_matches("/dev/").to_string())
            .unwrap_or_default();
        format!("{}  {physical}", d.media_type.as_deref().unwrap_or(""))
            .trim()
            .to_string()
    }
}

#[cfg(test)]
#[path = "tests/lifecycle.rs"]
mod tests;
