use super::super::OxydeApp;
use super::DuplicateWindow;
use crate::ui::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::ui::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_platform_api::models::DriveInfo;
use oxyde_search::commands::duplicates::{cancel_find_duplicates, DuplicateSearchState};
use std::sync::Arc;

/// Secondary searches must not keep Oxyde alive after its main window closes.
pub(crate) fn close_duplicate_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<DuplicateWindow>() {
            closed |= handle
                .update(cx, |this, window, _| {
                    cancel_find_duplicates(&this.cancellation);
                    window.remove_window();
                })
                .is_ok();
        }
    }
    closed
}

impl OxydeApp {
    pub(crate) fn open_duplicates(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.context_menus.clear();
        let folders = self.tab_folders();
        for handle in cx.windows() {
            if let Some(handle) = handle.downcast::<DuplicateWindow>() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |this, window, cx| {
                        this.add_tab_folders(folders, cx);
                        window.activate_window();
                    });
                });
                cx.notify();
                return;
            }
        }
        let owner = cx.entity().downgrade();
        let drives = self.places.drives.clone();
        let options = self
            .config
            .duplicate_search_options
            .as_ref()
            .and_then(|v| serde_json::from_value::<[bool; 3]>(v.clone()).ok())
            .unwrap_or([true, true, false]);
        let dimensions = self
            .config
            .duplicate_search_window_size
            .as_ref()
            .and_then(|v| serde_json::from_value::<[f32; 2]>(v.clone()).ok())
            .filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.0))
            .unwrap_or([960.0, 700.0]);
        let sources_width = self.config.duplicate_search_sidebar_width;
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
                    app_id: Some(crate::ui::APP_ID.into()),
                    window_decorations: crate::ui::window_decorations(),
                    window_bounds: Some(crate::ui::app::tool_geometry::restore(
                        "icons/copy.svg",
                        Bounds::new(
                            point(px(160.0), px(140.0)),
                            size(
                                px(dimensions[0]
                                    .clamp(660.0, 1800.0)
                                    .max(crate::ui::scale::logical(660.0))),
                                px(dimensions[1]
                                    .clamp(420.0, 1100.0)
                                    .max(crate::ui::scale::logical(420.0))),
                            ),
                        ),
                        cx,
                    )),
                    window_min_size: Some(size(
                        px(crate::ui::scale::logical(660.0)),
                        px(crate::ui::scale::logical(420.0)),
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
                        DuplicateWindow::new(
                            owner,
                            drives,
                            folders,
                            options,
                            sources_width,
                            window,
                            cx,
                        )
                    })
                },
            );
            if let Err(error) = result {
                log::error!("Cannot open duplicate search window: {error}");
            }
        });
        cx.notify();
    }

    /// The folders of the open tabs, in every main window, the active one first.
    fn tab_folders(&self) -> Vec<String> {
        let active = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab());
        let mut folders: Vec<String> = Vec::new();
        let mut add = |tab: &crate::ui::workspace::TabState| {
            if tab.archive_root.is_none()
                && super::locations::searchable_folder(&tab.path)
                && !folders
                    .iter()
                    .any(|folder| crate::ui::paths::paths_match(folder, &tab.path))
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
        folders
    }
}

impl DuplicateWindow {
    fn new(
        owner: WeakEntity<OxydeApp>,
        drives: Vec<DriveInfo>,
        folders: Vec<String>,
        options: [bool; 3],
        sources_width: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut locations = super::locations::Locations::default();
        for drive in &drives {
            locations.add_drive(
                drive.path.clone(),
                crate::ui::format::drive_name(drive, cx),
                Self::disk_label(drive, cx),
                crate::ui::components::icons::drive_icon_path(drive),
            );
        }
        for folder in folders {
            locations.add_folder(folder, super::locations::LocationKind::Tab);
        }
        if !locations.has_selection() {
            if let Some(drive) = drives.first() {
                locations.select(&drive.path);
            }
        }
        let weak = cx.entity().downgrade();
        let escape = weak.clone();
        let filter = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                String::new(),
                move |value, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.query = value.to_lowercase();
                        this.update_filter(cx);
                        this.results_scroll.set_offset(point(px(0.0), px(0.0)));
                        cx.notify();
                    });
                },
                |_, _| {},
                move |window, cx| {
                    let _ = escape.update(cx, |this, cx| this.escape(window, cx));
                },
                |_, _, _, _, _| {},
                TextInputOptions {
                    appearance: InputAppearance::Embedded,
                    clearable: true,
                    search: true,
                    ..Default::default()
                },
                window,
            )
        });
        // The window's Tab follows GPUI's order, which reaches a field through its handle.
        let _ = filter.read(cx).focus_handle.clone().tab_stop(true);
        crate::ui::components::tool_window::install_icon("icons/files.svg", window);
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
            subscriptions.push(cx.observe_release_in(&main, window, |this, _, window, _| {
                cancel_find_duplicates(&this.cancellation);
                window.remove_window();
            }));
        }
        let result_list = UniformListScrollHandle::new();
        let results_scroll = result_list.0.borrow().base_handle.clone();
        Self {
            owner,
            locations,
            options,
            // The window's Tab follows GPUI's order: only such handles are stops.
            locations_focus: cx.focus_handle().tab_stop(true),
            location_cursor: 0,
            shown_location: Default::default(),
            option_focus: [(); 3].map(|_| cx.focus_handle().tab_stop(true)),
            footer_focus: [(); 2].map(|_| cx.focus_handle().tab_stop(true)),
            groups: Arc::new(vec![]),
            collapsed: Default::default(),
            filter,
            query: String::new(),
            filtered: Vec::new(),
            result_rows: Arc::default(),
            result_revision: 0,
            result_list,
            results_focus: cx.focus_handle().tab_stop(true),
            result_cursor: 0,
            scrollbar_origins: Default::default(),
            grab_offset: 0.0,
            scroll_drag: None,
            results_scroll,
            sources_scroll: ScrollHandle::new(),
            sources_width: sources_width.filter(|width| width.is_finite() && *width > 0.0),
            resizing_sources: false,
            sources_grab: 0.0,
            rem_px: window.rem_size().as_f32(),
            viewport_width: window.viewport_size().width.as_f32(),
            running: false,
            searched: false,
            error: None,
            cancellation: Arc::new(DuplicateSearchState::new()),
            focus,
            _subscriptions: subscriptions,
            resize_task: None,
            filter_task: None,
            filtering: false,
            hovered_result: None,
            result_tooltip: None,
            tooltip_task: None,
        }
    }

    fn disk_label(d: &DriveInfo, cx: &App) -> String {
        if d.drive_type == "remote" {
            return cx.i18n().text(Message::SidebarNetwork).to_string();
        }
        // Linux names the disk by its device, `nvme1n1`, as `lsblk` lists it.
        let physical = crate::ui::format::physical_disk(d, cx.i18n())
            .map(|disk| disk.trim_start_matches("/dev/").to_string())
            .unwrap_or_default();
        format!("{}  {physical}", d.media_type.as_deref().unwrap_or(""))
            .trim()
            .to_string()
    }
}
