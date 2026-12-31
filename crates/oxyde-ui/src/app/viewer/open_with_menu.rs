//! « Open With » in the title bar of the Viewer's window: the recommended
//! applications under its button, then the system's chooser or Oxyde's prompt for
//! any other, as the file list's submenu offers them.
use super::Viewer;
use crate::{
    app::open_with::{application_icon, offers},
    components::{
        dropdown::{DropdownItem, GenericDropdown, IconName},
        popup,
    },
    i18n::{I18nContext, Message},
};
use gpui::{prelude::*, *};
use oxyde_core::models::application::{ApplicationChoice, ApplicationFit};
use std::rc::Rc;

#[derive(Default)]
pub(super) struct OpenWithMenu {
    /// The file the menu opens, while it is open.
    path: Option<String>,
    /// Missing while the applications load: the menu shows once they are known.
    items: Option<Vec<DropdownItem>>,
    scroll: UniformListScrollHandle,
}

impl Viewer {
    /// The shown file, when « Open With » applies to it.
    pub(super) fn open_with_path(&self) -> Option<String> {
        self.file
            .as_ref()
            .filter(|file| offers(&file.path, file.is_dir))
            .map(|file| file.path.clone())
            .filter(|path| {
                crate::platform::platform().open_with_applies(&mut std::iter::once(path.as_str()))
            })
    }

    pub(super) fn open_with_menu_open(&self) -> bool {
        self.open_with_menu.path.is_some()
    }

    fn close_open_with_menu(&mut self, cx: &mut Context<Self>) {
        self.open_with_menu = OpenWithMenu::default();
        cx.notify();
    }

    pub(super) fn toggle_open_with_menu(&mut self, cx: &mut Context<Self>) {
        if self.open_with_menu_open() {
            self.close_open_with_menu(cx);
            return;
        }
        let Some(path) = self.open_with_path() else {
            return;
        };
        self.open_with_menu = OpenWithMenu {
            path: Some(path.clone()),
            ..Default::default()
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let paths = vec![path.clone()];
            let found = tokio::task::spawn_blocking(move || {
                crate::platform::platform().open_with_choices(&paths)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = this.update(cx, |this, cx| {
                if this.open_with_menu.path.as_deref() != Some(path.as_str()) {
                    return;
                }
                let choices = found.unwrap_or_else(|error| {
                    log::warn!("Cannot list applications: {error}");
                    Vec::new()
                });
                this.open_with_menu.items = Some(this.open_with_items(choices, path, cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn open_with_items(
        &self,
        choices: Vec<ApplicationChoice>,
        path: String,
        cx: &mut Context<Self>,
    ) -> Vec<DropdownItem> {
        let viewer = cx.entity().downgrade();
        let default = cx.i18n().text(Message::OpenWithDefault).to_string();
        let mut items: Vec<DropdownItem> = choices
            .into_iter()
            .filter(|choice| choice.fit == ApplicationFit::Recommended)
            .map(|choice| {
                let (viewer, path, id) = (viewer.clone(), path.clone(), choice.id.clone());
                let item = DropdownItem::new(choice.name, move |_, cx| {
                    let _ = viewer.update(cx, |this, cx| {
                        this.open_with_application(id.clone(), path.clone(), cx)
                    });
                })
                .icon(application_icon(choice.icon.as_ref()));
                DropdownItem {
                    badge: choice.is_default.then(|| default.clone()),
                    ..item
                }
            })
            .collect();
        if !items.is_empty() {
            items.push(DropdownItem::separator());
        }
        items.push(
            DropdownItem::new(
                cx.i18n().text(Message::OpenWithOther).to_string(),
                move |_, cx| {
                    let _ = viewer.update(cx, |this, cx| this.choose_other_application(&path, cx));
                },
            )
            .icon(IconName::AppWindowPlus),
        );
        items
    }

    /// Opens the file with the chosen application and closes the window, as Open
    /// does: the application takes over.
    fn open_with_application(&mut self, id: String, path: String, cx: &mut Context<Self>) {
        self.close_open_with_menu(cx);
        let (owner, tab, window) = (
            self.owner.clone(),
            self.source.tab.clone(),
            self.detached_window,
        );
        // Opening pauses every Viewer's player, this one included: it must not be
        // borrowed by the event that asks for it.
        cx.defer(move |cx| {
            let _ = owner.update(cx, |owner, cx| {
                owner.enter_window_of_tab(&tab);
                owner.open_with_application(id, vec![path], false, cx);
            });
            if let Some(window) = window {
                let _ = window.update(cx, |_, window, cx| super::window::close(window, cx));
            }
        });
    }

    /// The system's chooser over this window; without one, Oxyde's prompt in the
    /// main window, brought forward. The window stays: the choice may be cancelled.
    fn choose_other_application(&mut self, path: &str, cx: &mut Context<Self>) {
        self.close_open_with_menu(cx);
        let (owner, tab, window) = (
            self.owner.clone(),
            self.source.tab.clone(),
            self.detached_window,
        );
        let paths = vec![path.to_owned()];
        cx.defer(move |cx| {
            use raw_window_handle::HasWindowHandle;
            let handle = window.and_then(|window| {
                window
                    .update(cx, |_, window, _| {
                        HasWindowHandle::window_handle(window)
                            .ok()
                            .map(|handle| handle.as_raw())
                    })
                    .ok()
                    .flatten()
            });
            if crate::platform::platform().choose_open_with_application(&paths, handle) {
                let _ = owner.update(cx, |owner, cx| {
                    for path in &paths {
                        owner.pause_viewer_media_for_external_open(path, cx);
                    }
                });
                return;
            }
            let main = owner.update(cx, |owner, cx| {
                owner.enter_window_of_tab(&tab);
                owner.show_open_with_prompt(paths, cx);
                owner.current_main_window()
            });
            if let Ok(Some(main)) = main {
                let _ = main.update(cx, |_, window, _| window.activate_window());
            }
        });
    }

    fn open_with_dropdown(&self, cx: &mut Context<Self>) -> Option<GenericDropdown<Viewer>> {
        let items = self.open_with_menu.items.clone()?;
        let close = cx.entity().downgrade();
        Some(GenericDropdown {
            id: "viewer-open-with-menu".into(),
            items,
            pins: Default::default(),
            reserve_icon_space: true,
            is_context_menu: false,
            shortcuts: false,
            scroll_handle: self.open_with_menu.scroll.clone(),
            h_app: cx.entity(),
            on_drag: Rc::new(|_, _, _, _, _| {}),
            on_close: Rc::new(move |_, cx| {
                let _ = close.update(cx, |this, cx| this.close_open_with_menu(cx));
            }),
            on_outside: None,
            is_dragging: false,
            width: None,
            min_width: None,
            max_height: crate::scale::logical(480.0),
            header: None,
            footer: None,
            on_item_hover: None,
            on_width_calculated: None,
            on_hover_change: None,
        })
    }

    /// `button`, which opens the menu under itself once the applications are known.
    pub(super) fn with_open_with_menu(
        &mut self,
        button: Stateful<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // Browsing to another file closes the menu of the previous one.
        if self.open_with_menu_open() && self.open_with_menu.path != self.open_with_path() {
            self.open_with_menu = OpenWithMenu::default();
        }
        let handle = cx.entity();
        let fallback = !popup::supported_source(&handle, cx);
        let below = point(
            px(0.0),
            crate::style::NAV_BAR_HEIGHT.to_pixels(window.rem_size()),
        );
        button
            .relative()
            .child(popup::anchored_surface(
                "viewer-open-with-menu",
                handle,
                |this| this.open_with_menu.items.is_some(),
                |this, _, cx| {
                    this.open_with_dropdown(cx)
                        .map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
                },
                |this, _, cx| this.close_open_with_menu(cx),
            ))
            // Where owned menu windows are not available, the menu draws in this window.
            .when_some(
                fallback.then(|| self.open_with_dropdown(cx)).flatten(),
                |button, menu| {
                    button.child(deferred(
                        anchored()
                            .position_mode(AnchoredPositionMode::Local)
                            .position(below)
                            .snap_to_window()
                            .child(menu),
                    ))
                },
            )
    }
}
