//! The context menu of a row or card. Where the secondary button also drags files, the
//! press selects the item and the menu opens at the release, as in Explorer.
use crate::app::{ContextMenuContent, ContextMenuInstance, OxydeApp, SECONDARY_DRAG};
use crate::components::{oxyde_context_menu_items, with_grid_sort};
use crate::i18n::I18nContext;
use crate::paths::paths_match;
use gpui::prelude::*;
use gpui::*;
use std::rc::Rc;

/// The item's own menu, or the text menu of its name while it is being renamed.
fn open(
    h: &Entity<OxydeApp>,
    pane_id: &str,
    path: &str,
    is_dir: bool,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut editing_input = None;
    let mut open_text_menu = false;
    h.update(cx, |this, cx| {
        if this.inline_rename && this.editing_path.as_deref() == Some(path) {
            editing_input = this.editing_view.clone();
            open_text_menu = this.context_menus.is_empty();
            return;
        }
        this.activate_pane(pane_id, cx);
        let is_pinned = this
            .places
            .pinned_items
            .iter()
            .any(|item| paths_match(&item.path, path));
        this.select_for_context_menu(pane_id, path, cx);
        this.note_clipboard(cx);
        this.context_menus.clear();
        this.context_menus.push(ContextMenuInstance {
            shortcuts: true,
            native_bounds: None,
            position,
            content: ContextMenuContent::Items(with_grid_sort(
                oxyde_context_menu_items(
                    cx.i18n(),
                    h.clone(),
                    is_dir,
                    is_pinned,
                    path.to_owned(),
                    this,
                ),
                this,
                h.clone(),
                pane_id,
                cx.i18n(),
            )),
            scroll_handle: UniformListScrollHandle::new(),
            width: px(0.0),
            open_left: false,
            hovered_item: None,
            native_request_id: None,
            open_up: false,
        });
        this.resolve_cloud_availability_menu(path, cx);
        this.offer_run_as_program(path, cx);
        this.show_pinned_shell_entries(this.context_action_paths(path), false, cx);
        cx.notify();
    });
    if open_text_menu {
        if let Some(input) = editing_input {
            let has_selection = input.read(cx).has_selection();
            h.update(cx, |this, cx| {
                this.open_text_context_menu(input, has_selection, position, window, cx);
            });
        }
    }
}

/// The secondary button's handlers of a file row or card.
pub(super) fn item_menu<E: StatefulInteractiveElement + FluentBuilder>(
    element: E,
    h: &Entity<OxydeApp>,
    pane_id: &str,
    path: &str,
    is_dir: bool,
) -> E {
    let target: Rc<(Entity<OxydeApp>, String, String)> =
        Rc::new((h.clone(), pane_id.to_owned(), path.to_owned()));
    element
        .on_mouse_down(MouseButton::Right, {
            let target = target.clone();
            move |event, window, cx| {
                cx.stop_propagation();
                let (h, pane_id, path) = &*target;
                if !SECONDARY_DRAG {
                    open(h, pane_id, path, is_dir, event.position, window, cx);
                    return;
                }
                // Selected at once, so that a drag takes it.
                h.update(cx, |this, cx| {
                    if this.inline_rename && this.editing_path.as_deref() == Some(path.as_str()) {
                        return;
                    }
                    this.activate_pane(pane_id, cx);
                    this.select_for_context_menu(pane_id, path, cx);
                    let paths = this.context_action_paths(path);
                    crate::platform::platform().prefetch_native_context_menu(&paths, false, true);
                });
            }
        })
        .when(SECONDARY_DRAG, |element| {
            element
                .on_aux_click(move |event, window, cx| {
                    if event.is_right_click() {
                        let (h, pane_id, path) = &*target;
                        open(h, pane_id, path, is_dir, event.position(), window, cx);
                    }
                })
                .secondary_drag()
        })
}
