//! Theme window: a gallery of built-in and user themes applied on selection, and the editor
//! of a user theme, which takes its place.
//! The selection and saved themes stay in `OxydeApp`; this window owns only the draft.

mod draft;
mod editor;
mod gallery;
mod menu;
mod miniature;
mod prompt;
mod render;

use super::OxydeApp;
use crate::elements::color_picker::MeasuredBounds;
use crate::i18n::{I18nContext, Message};
use draft::ThemeDraft;
use gpui::*;

const ICON: &str = "icons/palette.svg";
/// The built-in themes show without scrolling, on a screen that has the room.
const HEIGHT: Pixels = px(860.0);

pub(crate) fn close_theme_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<ThemeWindow>() {
            closed |= handle
                .update(cx, |this, window, cx| {
                    // Its previews go with it, or the main window would keep them.
                    this.end_previews(cx);
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window()
                })
                .is_ok();
        }
    }
    closed
}

/// Part of the color picker following the pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PickerPart {
    Field,
    Hue,
}

/// Keyboard stops of the window besides the draft's fields.
struct Stops {
    /// The switch following the system's mode.
    follow: FocusHandle,
    /// The light themes, one stop whose arrows choose the theme, then the dark ones.
    light: FocusHandle,
    dark: FocusHandle,
    /// Creates a theme from the one chosen, or edits it.
    edit: FocusHandle,
    delete: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    field: FocusHandle,
    hue: FocusHandle,
    prompt_cancel: FocusHandle,
    prompt_confirm: FocusHandle,
    /// The color vision choices, one stop whose arrows choose.
    vision: FocusHandle,
    close: FocusHandle,
}

pub struct ThemeWindow {
    owner: WeakEntity<OxydeApp>,
    draft: Option<ThemeDraft>,
    /// A question covering the window, answered before anything else.
    prompt: Option<prompt::ThemePrompt>,
    /// The menu of a theme of the gallery.
    menu: Option<menu::ThemeMenu>,
    focus: FocusHandle,
    stops: Stops,
    field_bounds: MeasuredBounds,
    hue_bounds: MeasuredBounds,
    drag: Option<PickerPart>,
    /// Colors waiting for their preview, and whether one is being derived.
    preview_wanted: Option<[u32; 6]>,
    previewing: bool,
    /// Scrolls the choice among the light (`true`) or dark themes into view once drawn.
    reveal: Option<bool>,
    /// The card the keyboard is on among the dark, then the light themes, for its menu.
    cursor_bounds: [MeasuredBounds; 2],
    /// Cards per row, as last drawn.
    columns: usize,
    _subscriptions: Vec<Subscription>,
}

impl OxydeApp {
    pub(crate) fn open_theme_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menus.clear();
        self.close_settings_list();
        cx.notify();
        if let Some(handle) = cx
            .windows()
            .into_iter()
            .find_map(|handle| handle.downcast::<ThemeWindow>())
        {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            });
            return;
        }
        let owner = cx.entity().downgrade();
        let title = cx.i18n().text(Message::ThemeWindowTitle);
        let height = HEIGHT.min(crate::components::tool_window::content_height_limit(
            window, cx,
        ));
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
                        ICON,
                        Bounds::new(point(px(180.0), px(120.0)), size(px(900.0), height)),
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
                move |window, cx| cx.new(|cx| ThemeWindow::new(owner, window, cx)),
            );
            if let Err(error) = result {
                log::error!("Cannot open theme window: {error}");
            }
        });
    }
}

impl ThemeWindow {
    fn new(owner: WeakEntity<OxydeApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let closing = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = closing.update(cx, |this, cx| this.end_previews(cx));
            crate::components::tool_window::close_transients(window, cx);
            true
        });
        crate::components::tool_window::install_icon(ICON, window);
        let mut subscriptions = Vec::new();
        let mut reveal = None;
        if let Some(main) = owner.upgrade() {
            let app = main.read(cx);
            reveal = Some(crate::theme::is_light_choice(
                app.theme_selection.shown(),
                app.custom_themes(),
            ));
            subscriptions.push(cx.observe_release_in(&main, window, |_, _, window, cx| {
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window()
            }));
        }
        Self {
            owner,
            draft: None,
            prompt: None,
            menu: None,
            focus,
            stops: Stops {
                follow: cx.focus_handle(),
                light: cx.focus_handle(),
                dark: cx.focus_handle(),
                edit: cx.focus_handle(),
                delete: cx.focus_handle(),
                cancel: cx.focus_handle(),
                save: cx.focus_handle(),
                field: cx.focus_handle(),
                hue: cx.focus_handle(),
                prompt_cancel: cx.focus_handle(),
                prompt_confirm: cx.focus_handle(),
                vision: cx.focus_handle(),
                close: cx.focus_handle(),
            },
            field_bounds: Default::default(),
            hue_bounds: Default::default(),
            drag: None,
            preview_wanted: None,
            previewing: false,
            reveal,
            cursor_bounds: Default::default(),
            columns: 1,
            _subscriptions: subscriptions,
        }
    }

    /// Closing drops an unsaved draft and shows the theme of the system's mode again.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_previews(cx);
        crate::components::tool_window::close_transients(window, cx);
        window.remove_window();
    }
}
