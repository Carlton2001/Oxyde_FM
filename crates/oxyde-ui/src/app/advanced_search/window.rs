use super::super::{ContextMenuContent, ContextMenuInstance};
use super::{parse_advanced_path, AdvancedSearchDialog, AdvancedSearchWindow, Opened, OxydeApp};
use crate::components::input::{InputAppearance, TextInputOptions};
use crate::{
    components::input::TextInput,
    i18n::{I18nContext, Message},
};
use gpui::*;
use oxyde_search::commands::search::AdvancedSearchOptions;

pub(crate) fn close_advanced_search_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<AdvancedSearchWindow>() {
            closed |= handle
                .update(cx, |_, window, cx| {
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window()
                })
                .is_ok();
        }
    }
    closed
}

/// Whether the window stays open for the folder chooser it asked for, which then comes
/// forward: Windows would destroy the chooser with it.
pub(super) fn keeps_open(owner: &WeakEntity<OxydeApp>, window: &Window, cx: &mut App) -> bool {
    let id = window.window_handle().window_id();
    crate::app::file_chooser::keeps_open_for_chooser(owner, id, cx)
}

/// Closes the window as its close button does; see `keeps_open`.
pub(super) fn close(owner: &WeakEntity<OxydeApp>, window: &mut Window, cx: &mut App) {
    if keeps_open(owner, window, cx) {
        return;
    }
    crate::components::tool_window::close_transients(window, cx);
    window.remove_window()
}

impl OxydeApp {
    pub(crate) fn open_advanced_search(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.context_menus.clear();
        self.close_settings_list();
        let active_pane = self.state.active_pane_id.clone();
        let tab = self.state.find_pane(&active_pane).map(|p| p.active_tab());
        let shown = tab.map(|tab| tab.path.clone()).unwrap_or_default();
        for handle in cx.windows() {
            if let Some(handle) = handle.downcast::<AdvancedSearchWindow>() {
                // A window opened from another pane would validate into that pane, and an
                // untouched one opened from another location would search it: replace them.
                let current = handle
                    .update(cx, |window, _, _| {
                        window.advanced_search.as_ref().is_some_and(|d| {
                            d.pane == active_pane
                                && !d.opened.outdated(&shown, &d.values, d.flags, d.unit)
                        })
                    })
                    .unwrap_or(false);
                if current {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.activate_window());
                    });
                    cx.notify();
                    return;
                }
                let _ = handle.update(cx, |_, window, cx| {
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window()
                });
            }
        }
        let pane = self.state.active_pane_id.clone();
        let Some(tab) = self.state.find_pane(&pane).map(|p| p.active_tab()) else {
            return;
        };
        let (root, old) = super::super::search::parse_search_path(&tab.path)
            .unwrap_or((tab.path.clone(), String::new()));
        let options = parse_advanced_path(&tab.path)
            .map(|(_, options)| options)
            .unwrap_or(AdvancedSearchOptions {
                query: old,
                recursive: true,
                ..Default::default()
            });
        // Wide enough for the text fields; short values keep their own width.
        let rem = self.ui_rem_size() as f32;
        let owner = cx.entity().downgrade();
        let title = cx.i18n().text(Message::ToolSearch);
        // A new window draws synchronously; defer until the owner update ends.
        cx.defer(move |cx| {
            if owner.upgrade().is_none() {
                return;
            }
            let result = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(crate::app::tool_geometry::restore(
                        "icons/search.svg",
                        Bounds::new(point(px(160.0), px(140.0)), size(px(rem * 35.0), px(520.0))),
                        cx,
                    )),
                    is_resizable: false,
                    is_minimizable: false,
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| {
                        AdvancedSearchWindow::new(owner, pane, shown, root, options, window, cx)
                    })
                },
            );
            if let Err(error) = result {
                log::error!("Cannot open advanced search window: {error}");
            }
        });
        cx.notify();
    }
}

impl AdvancedSearchWindow {
    pub(super) fn new(
        owner: WeakEntity<OxydeApp>,
        pane: String,
        tab: String,
        root: String,
        options: AdvancedSearchOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let unit = if options
            .min_size
            .into_iter()
            .chain(options.max_size)
            .any(|v| v % 1024 != 0)
        {
            0
        } else {
            1
        };
        let divisor = 1024u64.pow(unit as u32);
        let date = |v: Option<u64>| {
            v.and_then(|v| chrono::DateTime::from_timestamp_millis(v as i64))
                .map(|v| {
                    v.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d")
                        .to_string()
                })
                .unwrap_or_default()
        };
        let values = vec![
            options.query.clone(),
            root,
            options.content.clone(),
            options
                .min_size
                .map(|v| (v / divisor).to_string())
                .unwrap_or_default(),
            options
                .max_size
                .map(|v| (v / divisor).to_string())
                .unwrap_or_default(),
            date(options.min_date),
            date(options.max_date),
        ];
        let (show_hidden, show_system) = owner.upgrade().map_or((false, false), |owner| {
            let owner = owner.read(cx);
            (owner.show_hidden, owner.show_system)
        });
        let mut inputs = Vec::new();
        for (index, value) in values.iter().enumerate() {
            let change = cx.entity().downgrade();
            let enter = cx.entity().downgrade();
            let escape = cx.entity().downgrade();
            let menu = cx.entity().downgrade();
            inputs.push(cx.new(|cx| {
                let input = TextInput::new(
                    cx,
                    "",
                    value.clone(),
                    move |value, _, cx| {
                        let _ = change.update(cx, |this, cx| {
                            if let Some(d) = &mut this.advanced_search {
                                d.values[index] = value.into();
                                d.error = false;
                            }
                            cx.notify();
                        });
                    },
                    move |window, cx| {
                        if index != 1 {
                            let _ = enter
                                .update(cx, |this, cx| this.submit_advanced_search(window, cx));
                            return;
                        }
                        // Enter checks the folder, after the field's own update, which
                        // writing the checked path back would collide with.
                        let enter = enter.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = enter
                                .update(cx, |this, cx| this.check_search_folder(false, window, cx));
                        });
                    },
                    move |window, cx| {
                        let _ =
                            escape.update(cx, |this, cx| this.close_advanced_search(window, cx));
                    },
                    move |input, selected, position, window, cx| {
                        let _ = menu.update(cx, |this, cx| {
                            this.open_text_context_menu(input, selected, position, window, cx)
                        });
                    },
                    TextInputOptions {
                        appearance: InputAppearance::Embedded,
                        // Sizes and dates are too short to spare room for a clear button.
                        clearable: index < 3,
                        ..Default::default()
                    },
                    window,
                );
                // The folder completes and is checked as the path bar's is.
                if index == 1 {
                    input.with_path_submit(show_hidden, show_system)
                } else {
                    input
                }
            }));
        }
        let focus = inputs[0].read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        let flags = [
            options.regex,
            options.content_regex,
            options.recursive,
            options.archives,
            options.case_sensitive,
            options.ignore_accents,
        ];
        let advanced_search = Some(AdvancedSearchDialog {
            opened: Opened {
                tab,
                values: values.clone(),
                flags,
                unit,
            },
            inputs,
            values,
            flags,
            unit,
            error: false,
            focus: cx.focus_handle(),
            pane,
            calendar: None,
            calendar_focus: cx.focus_handle(),
            calendar_anchors: [None; 2],
            controls: (0..15).map(|_| cx.focus_handle()).collect(),
            folder_check: None,
            folder_shake: 0,
        });
        let closing = owner.clone();
        window.on_window_should_close(cx, move |window, cx| {
            if keeps_open(&closing, window, cx) {
                return false;
            }
            crate::components::tool_window::close_transients(window, cx);
            true
        });
        crate::components::tool_window::install_icon("icons/scan-search.svg", window);
        let mut subscriptions = Vec::new();
        if let Some(main) = owner.upgrade() {
            subscriptions.push(cx.observe_release_in(&main, window, |_, _, window, cx| {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            }));
        }
        Self {
            owner,
            advanced_search,
            context_menus: Vec::new(),
            list: None,
            list_dismissed: None,
            calendar_dismissed: None,
            calendar_day: 1,
            list_anchors: Default::default(),
            handle: cx.entity().downgrade(),
            scrollbar_origins: std::collections::HashMap::new(),
            grab_offset: 0.0,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn open_text_context_menu(
        &mut self,
        input: Entity<TextInput>,
        has_selection: bool,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::components::dropdown::{DropdownItem, IconName};

        let Some(handle) = self.handle.upgrade() else {
            return;
        };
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

    pub(super) fn close_advanced_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.context_menus.is_empty() {
            self.context_menus.clear();
        } else if self
            .advanced_search
            .as_mut()
            .is_some_and(|d| d.calendar.take().is_some())
        {
            // Escape dismisses the date picker before closing the tool window.
        } else {
            close(&self.owner, window, cx);
        }
        cx.notify();
    }

    /// Asks for the folder to search in Oxyde's chooser above this window, starting
    /// from the one typed; the chooser falls back to another when it cannot list it.
    pub(super) fn choose_search_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(d) = &self.advanced_search else {
            return;
        };
        let typed = d.values[1].trim();
        let start = if typed.is_empty() {
            crate::workspace::WorkspaceState::home_location().into()
        } else {
            oxyde_core::utils::path_text::decode(typed)
        };
        let title = cx
            .i18n()
            .text(Message::AdvancedChooseFolderTitle)
            .to_string();
        let accept = cx
            .i18n()
            .text(Message::AdvancedChooseFolderAccept)
            .to_string();
        let this = cx.entity().downgrade();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.choose_folder(title, accept, start, window, cx, move |_, folder, cx| {
                let folder = oxyde_core::utils::path_text::encode(&folder);
                let _ = this.update(cx, |this, cx| {
                    if let Some(d) = &mut this.advanced_search {
                        d.values[1] = folder.clone();
                        d.error = false;
                        d.inputs[1].update(cx, |input, cx| input.set_content(folder, cx));
                    }
                    cx.notify();
                });
            });
        });
    }
}
