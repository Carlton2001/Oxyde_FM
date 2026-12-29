use super::{PropertiesDialog, PropertiesWindow};
use crate::app::OxydeApp;
use crate::app::{ContextMenuContent, ContextMenuInstance};
use crate::components::input::TextInput;
use crate::i18n::{I18nContext, Message};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::FolderSizeResult;
use std::collections::HashMap;

pub(crate) fn close_properties_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for window in cx.windows() {
        if let Some(window) = window.downcast::<PropertiesWindow>() {
            closed |= window
                .update(cx, |_, window, cx| {
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window()
                })
                .is_ok();
        }
    }
    closed
}

/// Closes the Properties windows of the main window `owner`, which closes; false when
/// one is applying permissions, which closing would stop half-way.
pub(crate) fn close_properties_windows_of(owner: WindowId, cx: &mut App) -> bool {
    let owned: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<PropertiesWindow>())
        .filter(|window| {
            window
                .read(cx)
                .is_ok_and(|view| view.owner_window.window_id() == owner)
        })
        .collect();
    let saving = owned.iter().find(|window| {
        window.read(cx).is_ok_and(|view| {
            view.properties_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.saving)
        })
    });
    if let Some(saving) = saving {
        let _ = saving.update(cx, |_, window, _| window.activate_window());
        return false;
    }
    for window in owned {
        let _ = window.update(cx, |_, window, cx| {
            crate::components::tool_window::close_transients(window, cx);
            window.remove_window()
        });
    }
    true
}

impl OxydeApp {
    pub(crate) fn open_file_properties(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_properties_for_paths(vec![path], window, cx);
    }

    pub(crate) fn open_properties_for_paths(
        &mut self,
        mut paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        paths.sort();
        paths.dedup();
        let Some(path) = paths.first().cloned() else {
            return;
        };
        self.context_menus.clear();
        if paths.len() == 1 && path == "trash://" {
            self.open_trash_settings(window, cx);
            return;
        }
        // Servers and shares by URI: nothing local to describe (Alt+Enter).
        if paths
            .iter()
            .any(|path| crate::platform::platform().is_remote_uri(path))
        {
            return;
        }
        if paths.len() == 1 && path == "__network_vincinity__" {
            cx.spawn(async move |_, _| {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::platform::platform().show_properties_dialog(&path)
                })
                .await;
            })
            .detach();
            return;
        }
        let drive = self
            .places
            .drives
            .iter()
            .find(|drive| crate::paths::paths_match(&drive.path, &path))
            .cloned();
        let measured = self.known_folder_sizes(&paths);
        self.open_properties_window(paths, drive, false, measured, window, cx);
    }

    /// Properties of an unmounted volume of the sidebar, from what the system knows of it
    /// without mounting it: no space used nor dates.
    pub(crate) fn open_volume_properties(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menus.clear();
        let Some(drive) = self
            .places
            .unmounted_volumes
            .iter()
            .find(|volume| volume.id == id)
            .map(crate::platform::UnmountedVolume::as_drive)
        else {
            cx.notify();
            return;
        };
        // Names the window, which has no file to load, so that it comes forward again.
        self.open_properties_window(
            vec![format!("volume:{id}")],
            Some(drive),
            true,
            HashMap::new(),
            window,
            cx,
        );
    }

    /// `measured` holds the sizes already known among `paths`, which are not walked.
    fn open_properties_window(
        &mut self,
        paths: Vec<String>,
        drive: Option<oxyde_platform_api::models::DriveInfo>,
        unmounted: bool,
        measured: HashMap<String, FolderSizeResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = paths.first().cloned() else {
            return;
        };
        // The same items' Properties already open come forward, measured once.
        for open in cx.windows() {
            let Some(open) = open.downcast::<PropertiesWindow>() else {
                continue;
            };
            let same = open.read(cx).is_ok_and(|properties| {
                properties
                    .properties_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.paths == paths)
            });
            if same {
                let _ = open.update(cx, |_, window, _| window.activate_window());
                return;
            }
        }
        let system = cfg!(target_os = "windows") && !self.any_in_archive(&paths);
        let owner = cx.entity().downgrade();
        let owner_window = window.window_handle();
        let title = cx.i18n().text(Message::Properties);
        let origin = window.bounds().origin + point(px(48.0), px(48.0));
        let native_owner = raw_window_handle::HasWindowHandle::window_handle(window)
            .ok()
            .map(|handle| handle.as_raw());
        cx.defer(move |cx| {
            if owner.upgrade().is_none() {
                return;
            }
            let result = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(crate::app::tool_geometry::restore(
                        "icons/settings-2.svg",
                        Bounds::new(origin, size(px(540.0), px(600.0))),
                        cx,
                    )),
                    is_resizable: false,
                    is_minimizable: false,
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title),
                        ..Default::default()
                    }),
                    // Wayland and X11 parent the window at creation, above its owner.
                    #[cfg(target_os = "linux")]
                    kind: WindowKind::Floating,
                    ..Default::default()
                },
                move |window, cx| {
                    window.on_window_should_close(cx, |window, cx| {
                        // Closing while permissions are being applied would stop them half-way.
                        let saving =
                            window
                                .root::<PropertiesWindow>()
                                .flatten()
                                .is_some_and(|view| {
                                    view.read(cx)
                                        .properties_dialog
                                        .as_ref()
                                        .is_some_and(|dialog| dialog.saving)
                                });
                        if saving {
                            return false;
                        }
                        crate::components::tool_window::close_transients(window, cx);
                        true
                    });
                    if let (Some(owner), Ok(handle)) = (
                        native_owner,
                        raw_window_handle::HasWindowHandle::window_handle(window),
                    ) {
                        if let Err(error) =
                            crate::platform::platform().set_window_owner(handle.as_raw(), owner)
                        {
                            log::warn!("Cannot attach properties window to Oxyde: {error}");
                        }
                    }
                    cx.new(|cx| {
                        let focus = cx.focus_handle();
                        window.focus(&focus, cx);
                        crate::components::tool_window::install_icon(
                            "icons/sliders-horizontal.svg",
                            window,
                        );
                        let mut subscriptions = Vec::new();
                        if let Some(main) = owner.upgrade() {
                            subscriptions.push(cx.observe_release_in(
                                &main,
                                window,
                                |_, _, window, cx| {
                                    crate::components::tool_window::close_transients(window, cx);
                                    window.remove_window()
                                },
                            ));
                        }
                        let mut view = PropertiesWindow {
                            owner,
                            owner_window,
                            properties_dialog: Some(PropertiesDialog {
                                path: path.clone(),
                                paths: paths.clone(),
                                selection: None,
                                revision: 0,
                                properties: None,
                                drive,
                                unmounted,
                                calculating: false,
                                error: None,
                                focus,
                                cancel_focus: cx.focus_handle(),
                                ok_focus: cx.focus_handle(),
                                system,
                                system_focus: cx.focus_handle(),
                                tabs_focus: cx.focus_handle(),
                                tab: super::PropertiesTab::General,
                                permissions: None,
                                shortcut_inputs: Vec::new(),
                                run_window: 1,
                                run_menu: None,
                                run_focus: cx.focus_handle(),
                                run_bounds: None,
                                saving: false,
                                validation_error: None,
                            }),
                            context_menus: Vec::new(),
                            scrollbar_origins: Default::default(),
                            _subscriptions: subscriptions,
                            _calculation: None,
                            cancellation: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                                false,
                            )),
                        };
                        if unmounted {
                            // Everything shown is in `drive`.
                        } else if paths.len() > 1 {
                            view.load_selection(paths, measured, cx);
                        } else {
                            let measured = measured.get(&path).cloned();
                            view.load(path, measured, cx);
                        }
                        view
                    })
                },
            );
            if let Err(error) = result {
                log::error!("Cannot open properties window: {error}");
            }
        });
        cx.notify();
    }
}

impl PropertiesWindow {
    pub(super) fn use_system_icons(&self, cx: &App) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).use_system_icons())
    }
}

impl Render for PropertiesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        window.set_window_title(cx.i18n().text(Message::Properties).as_ref());
        if let Some(owner) = self.owner.upgrade() {
            window.set_rem_size(px(owner.read(cx).ui_rem_size() as f32));
        }
        let handle = cx.entity();
        let mut root = div()
            .size_full()
            .relative()
            .bg(theme.active_background)
            .text_color(theme.text)
            .font_family("Inter")
            .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
            .text_size(rems(0.8125))
            .line_height(relative(1.25));
        if self.properties_dialog.is_some() {
            root = root.child(super::dialog::render(self, handle.clone(), window, cx));
        }
        for (index, menu) in self.context_menus.iter().enumerate() {
            let crate::app::ContextMenuContent::Items(items) = &menu.content else {
                continue;
            };
            let close = handle.clone();
            if crate::components::popup::supported(window, cx) {
                let scroll = menu.scroll_handle.clone();
                crate::components::popup::text_menu(
                    format!("properties-text-menu-{index}"),
                    crate::components::popup::PopupAnchor::point(menu.position, false),
                    close.clone(),
                    handle.clone(),
                    items.clone(),
                    scroll.clone(),
                    None,
                    window,
                    cx,
                    move |view| {
                        view.context_menus.get(index).is_some_and(|menu| {
                            std::rc::Rc::ptr_eq(&menu.scroll_handle.0, &scroll.0)
                        })
                    },
                    |view, _, cx| {
                        view.context_menus.clear();
                        cx.notify();
                    },
                );
                continue;
            }
            {
                root = root.child(deferred(
                    anchored().position(menu.position).snap_to_window().child(
                        crate::components::dropdown::GenericDropdown {
                            id: ("properties-menu", index).into(),
                            items: items.clone(),
                            pins: Default::default(),
                            reserve_icon_space: true,
                            is_context_menu: true,
                            shortcuts: menu.shortcuts,
                            scroll_handle: menu.scroll_handle.clone(),
                            h_app: handle.clone(),
                            on_drag: std::rc::Rc::new(|_, _, _, _, _| {}),
                            on_close: std::rc::Rc::new(move |_, cx| {
                                close.update(cx, |this, cx| {
                                    this.context_menus.clear();
                                    cx.notify();
                                })
                            }),
                            on_outside: None,
                            is_dragging: false,
                            width: None,
                            min_width: None,
                            max_height: crate::components::client_decorations::content_bounds(
                                window,
                            )
                            .size
                            .height
                            .as_f32(),
                            header: None,
                            footer: None,
                            on_item_hover: None,
                            on_width_calculated: None,
                            on_hover_change: None,
                        },
                    ),
                ));
            }
        }
        crate::components::client_decorations::frame(root, theme.border, window, cx)
    }
}

impl PropertiesWindow {
    pub(crate) fn open_text_context_menu(
        &mut self,
        input: Entity<TextInput>,
        has_selection: bool,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::components::dropdown::{DropdownItem, IconName};

        let handle = cx.entity();
        let can_paste = cx
            .read_from_clipboard()
            .and_then(|clipboard| clipboard.text())
            .is_some();

        let mut items = Vec::new();
        for (label, command, is_dimmed) in [
            (Message::Cut, 0u8, !has_selection),
            (Message::Copy, 1u8, !has_selection),
            (Message::Paste, 2u8, !can_paste),
            (Message::SelectAll, 3u8, false),
        ] {
            if command == 3 {
                items.push(DropdownItem::separator());
            }
            let h = handle.downgrade();
            let target_input = input.clone();
            let mut item =
                DropdownItem::new(cx.i18n().text(label).to_string(), move |window, app| {
                    target_input.update(app, |input, cx| match command {
                        0 => input.cut_selected_text(window, cx),
                        1 => input.copy_selected_text(cx),
                        2 => input.paste_from_clipboard(window, cx),
                        _ => input.select_all_text(cx),
                    });
                    let _ = h.update(app, |_this, cx| {
                        cx.notify();
                    });
                });
            item.icon = match command {
                0 => Some(IconName::Scissors),
                1 => Some(IconName::Copy),
                2 => Some(IconName::ClipboardPaste),
                3 => Some(IconName::SquaresUnite),
                _ => None,
            };
            item.is_dimmed = is_dimmed;
            items.push(item);
        }

        self.context_menus.clear();
        self.context_menus.push(ContextMenuInstance {
            shortcuts: true,
            native_bounds: None,
            position,
            content: ContextMenuContent::Items(items),
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        cx.notify();
    }
}
