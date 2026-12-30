//! The ghost of a drag under Wayland, where GPUI would draw it in its window only, cut at
//! its edge. A window opened as the drag starts becomes the icon of a drag the compositor
//! runs from then on, in Oxyde's windows as outside them, where it draws nothing of it.
//! Over Oxyde's windows it shows what a release does there; outside them, the receiver
//! chooses, unless it is a tab. A drag Oxyde cannot offer stays GPUI's, and X11 runs no
//! such drag: the window then shows nothing and closes with the drag.
use super::super::OxydeApp;
use crate::components::tabs::TabDragPreview;
use crate::i18n::Message;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The icon waiting for the drag, or showing it.
#[derive(Default)]
struct IconWindow {
    /// The entity GPUI drags, whose release ends the drag.
    token: Option<EntityId>,
    handle: Option<WindowHandle<Icon>>,
}
impl Global for IconWindow {}

enum Content {
    Files {
        paths: Vec<String>,
        is_dir: bool,
    },
    /// Outside Oxyde's windows, releasing the tab opens it in a window of its own, unless
    /// it is its window's only one.
    Tab {
        preview: TabDragPreview,
        detaches: bool,
    },
}

struct Icon {
    app: WeakEntity<OxydeApp>,
    content: Content,
    _subscription: Option<Subscription>,
}

/// Transparent margin around the ghost for its shadow, as native tooltips reserve.
fn shadow_inset(rem: Pixels) -> Pixels {
    rem * 2.0
}

/// Opens the icon of the files the drag of `token` carries, at the place GPUI gives the
/// ghost: right of the pointer and below it.
pub(in crate::app) fn open_files(
    token: EntityId,
    paths: Vec<String>,
    is_dir: bool,
    app: &Entity<OxydeApp>,
    window: &Window,
    cx: &mut App,
) {
    let rem = window.rem_size();
    let hotspot = point(rem * 0.75, rem * 0.25);
    open(
        token,
        Content::Files { paths, is_dir },
        point(-hotspot.x, -hotspot.y),
        app.downgrade(),
        window,
        cx,
    );
}

/// Opens the icon of the tab `preview` shows, held at `grip` as in its strip.
pub(in crate::app) fn open_tab(
    preview: &Entity<TabDragPreview>,
    grip: Point<Pixels>,
    detaches: bool,
    app: WeakEntity<OxydeApp>,
    window: &Window,
    cx: &mut App,
) {
    let content = Content::Tab {
        preview: preview.read(cx).clone(),
        detaches,
    };
    let token = preview.entity_id();
    open(token, content, grip, app, window, cx);
    cx.observe_release(preview, move |_, cx| close_for(token, cx))
        .detach();
}

/// Opens the icon for the drag of `token`, `grip` of its content under the pointer, and
/// closes it with that drag.
fn open(
    token: EntityId,
    content: Content,
    grip: Point<Pixels>,
    app: WeakEntity<OxydeApp>,
    parent: &Window,
    cx: &mut App,
) {
    close(cx);
    cx.default_global::<IconWindow>().token = Some(token);
    let rem = parent.rem_size();
    let inset = shadow_inset(rem);
    cx.defer(move |cx| {
        if cx.default_global::<IconWindow>().token != Some(token) {
            return;
        }
        let result = cx.open_window(
            WindowOptions {
                app_id: Some(crate::APP_ID.into()),
                kind: WindowKind::PopUp,
                titlebar: None,
                focus: false,
                show: false,
                window_background: WindowBackgroundAppearance::Transparent,
                is_resizable: false,
                is_minimizable: false,
                is_movable: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Point::default(),
                    size(rem * 28.0, rem * 5.0),
                ))),
                drag_icon: Some(point(grip.x + inset, grip.y + inset)),
                ..Default::default()
            },
            |window, cx| {
                window.set_rem_size(rem);
                cx.new(|cx| Icon {
                    // What a release does changes with the keys and the target.
                    _subscription: app
                        .upgrade()
                        .map(|app| cx.observe(&app, |_, _, cx| cx.notify())),
                    app,
                    content,
                })
            },
        );
        match result {
            Ok(handle) => cx.default_global::<IconWindow>().handle = Some(handle),
            Err(error) => log::warn!("Cannot create the drag icon: {error}"),
        }
    });
}

/// Closes the icon of the drag of `token`, released.
pub(in crate::app) fn close_for(token: EntityId, cx: &mut App) {
    if cx
        .try_global::<IconWindow>()
        .is_some_and(|state| state.token == Some(token))
    {
        close(cx);
    }
}

fn close(cx: &mut App) {
    let state = cx.default_global::<IconWindow>();
    state.token = None;
    if let Some(handle) = state.handle.take() {
        // Closing a window can enter GPUI. Defer it.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }
}

impl Render for Icon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let over = cx.platform_drag_over();
        let content = match &self.content {
            Content::Files { paths, is_dir } => {
                let app = self.app.upgrade();
                // Over Oxyde's windows, what a release does there, as in the window.
                let ghost = match app.filter(|_| over.is_some()) {
                    Some(app) => {
                        let app = app.read(cx);
                        let (copy, new_tab, refused, secondary) = (
                            app.drag_copy_mode,
                            app.drag_new_tab,
                            app.drag_target_refused,
                            app.drag_secondary,
                        );
                        let program = app.dragged_program().map(str::to_owned);
                        // The compositor runs the drag: it has no action for links.
                        super::ghost_content(
                            paths, *is_dir, copy, new_tab, refused, false, secondary, None,
                            program, cx,
                        )
                    }
                    None => super::files_ghost(paths, *is_dir, cx),
                };
                ghost
                    .font_weight(FontWeight::NORMAL)
                    .text_color(cx.theme().text)
                    .into_any_element()
            }
            // Over its own window the strips and zones tell where it goes; over another,
            // that it joins it.
            Content::Tab { preview, detaches } => {
                let action = match over {
                    Some((_, true)) => None,
                    Some((_, false)) => Some((Message::DragTabJoinWindow, true)),
                    None if *detaches => Some((Message::MoveTabToNewWindow, true)),
                    None => Some((Message::DragUnavailable, false)),
                };
                super::tab_ghost(preview, action, cx)
            }
        };
        MeasuredIcon { content }
    }
}

/// The ghost at its inset, the window taking its size and the shadow's margins.
struct MeasuredIcon {
    content: AnyElement,
}

impl Element for MeasuredIcon {
    type RequestLayoutState = Size<Pixels>;
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Size<Pixels>) {
        let inset = shadow_inset(window.rem_size()) * 2.0;
        let content = self
            .content
            .layout_as_root(AvailableSpace::min_size(), window, cx);
        let measured = size(
            (content.width + inset).ceil(),
            (content.height + inset).ceil(),
        );
        let style = Style {
            size: size(measured.width.into(), measured.height.into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), measured)
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        measured: &mut Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let inset = shadow_inset(window.rem_size());
        self.content.prepaint_at(point(inset, inset), window, cx);
        if window.viewport_size() != *measured {
            let measured = *measured;
            let handle = window.window_handle();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.resize(measured));
            });
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.paint(window, cx);
    }
}
