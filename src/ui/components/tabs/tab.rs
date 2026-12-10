use crate::ui::components::tooltip::NativeTooltipExt;
use crate::ui::scale::rem_pixels;
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The type a tab dragged out of its window is offered under, private to Oxyde.
const TAB_DRAG_MIME: &str = "application/x-oxyde-tab";
/// The size of the same icons in the list and the sidebar.
const ICON_SIZE: Rems = rems(1.0);
/// Space between the icon, the label and the close button.
const GAP: Rems = rems(0.5);
const LEADING_PADDING: Rems = rems(0.75);

#[derive(Clone)]
pub enum TabIcon {
    Svg(&'static str),
    Item {
        path: String,
        icon: crate::ui::components::icons::IconType,
        system: bool,
    },
}

impl TabIcon {
    pub(crate) fn render(&self, color: Hsla, theme: &crate::ui::theme::OxydeTheme) -> AnyElement {
        match self {
            Self::Svg(path) => svg()
                .path(*path)
                .size(ICON_SIZE)
                .text_color(color)
                .into_any_element(),
            Self::Item { path, icon, system } => crate::ui::components::icons::render_file_icon(
                path.clone(),
                *icon,
                ICON_SIZE,
                theme,
                *system,
                false,
            ),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum TabPosition {
    First,
    Middle,
    Last,
}

#[derive(Clone)]
pub struct TabDragPreview {
    pub label: String,
    pub icon: TabIcon,
    /// The dragged tab's width, kept so the ghost does not change size when lifted.
    pub width: Option<Pixels>,
}

/// Whether a window of its own shows the tab being dragged: the one GPUI draws in the
/// window it left stays empty.
#[derive(Default)]
pub struct TabDragShownElsewhere(pub bool);
impl Global for TabDragShownElsewhere {}

impl Render for TabDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shown by a window of its own (Windows) or as the drag's icon (Wayland).
        if cx.platform_drag_shows_icon()
            || cx
                .try_global::<TabDragShownElsewhere>()
                .is_some_and(|elsewhere| elsewhere.0)
        {
            return div();
        }
        self.element(cx)
    }
}

impl TabDragPreview {
    /// The active tab lifted from the strip: same height, margins, text and icon.
    pub fn element(&self, cx: &App) -> Div {
        self.element_with(None, cx)
    }

    /// The lifted tab with `below` under its name, the box growing down to hold it.
    pub fn element_with(&self, below: Option<AnyElement>, cx: &App) -> Div {
        let theme = *cx.theme();
        let row = div()
            .pl(LEADING_PADDING)
            .pr(rems(1.25))
            .h(crate::ui::style::TAB_BAR_HEIGHT)
            .map(|row| match self.width {
                Some(width) => row.w(width),
                None => row.max_w(crate::ui::style::TAB_MAX_WIDTH),
            })
            .flex()
            .items_center()
            .gap(GAP)
            .child(self.icon.render(theme.text, &theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.label.clone()),
            );
        // Drawn apart from the window's tree, by GPUI or in a window of its own: nothing
        // passes the interface's font down to it.
        div()
            .bg(theme.tab_active)
            .rounded(rems(0.25))
            .border(rems(0.0625))
            .border_color(theme.menu_border)
            .text_color(theme.text)
            .font_family("Inter")
            .text_size(rems(0.8125))
            .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
            .opacity(0.95)
            .shadow(crate::ui::style::rem_shadow(true))
            .flex()
            .flex_col()
            .child(row)
            .when_some(below, |ghost, below| {
                ghost.child(
                    div()
                        .pl(LEADING_PADDING)
                        .pr(rems(0.75))
                        .pb(rems(0.5))
                        .child(below),
                )
            })
    }
}

pub struct Tab {
    id: ElementId,
    selected: bool,
    position: TabPosition,
    label: SharedString,
    tooltip_path: Option<SharedString>,
    icon: Option<TabIcon>,
    on_click: Option<Box<dyn Fn(&mut Window, &mut App) + 'static>>,
    on_middle_click: Option<Box<dyn Fn(&mut Window, &mut App) + 'static>>,
    on_right_click: Option<Box<dyn Fn(&mut Window, &mut App, Point<Pixels>) + 'static>>,
    on_bounds: Option<Box<dyn Fn(Bounds<Pixels>, &mut App) + 'static>>,
    on_close: Option<Box<dyn Fn(&mut Window, &mut App) + 'static>>,
    drag_refinement: Option<Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div> + 'static>>,
    is_dragging: bool,
    opened_at: Option<std::time::Instant>,
}

/// How long a new tab's flash takes to fade, so it is spotted at first glance.
pub const OPENING_FLASH_DURATION: std::time::Duration = std::time::Duration::from_millis(700);

impl Tab {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            selected: false,
            position: TabPosition::First,
            label: label.into(),
            tooltip_path: None,
            icon: None,
            on_click: None,
            on_middle_click: None,
            on_right_click: None,
            on_bounds: None,
            on_close: None,
            drag_refinement: None,
            is_dragging: false,
            opened_at: None,
        }
    }

    /// The moment the tab was created: it flashes from then on.
    pub fn opened_at(mut self, opened_at: Option<std::time::Instant>) -> Self {
        self.opened_at = opened_at;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn tooltip_path(mut self, path: impl Into<SharedString>) -> Self {
        self.tooltip_path = Some(path.into());
        self
    }

    pub fn position(mut self, position: TabPosition) -> Self {
        self.position = position;
        self
    }

    pub fn icon(mut self, icon: TabIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    pub fn on_middle_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_middle_click = Some(Box::new(f));
        self
    }

    pub fn on_right_click(
        mut self,
        f: impl Fn(&mut Window, &mut App, Point<Pixels>) + 'static,
    ) -> Self {
        self.on_right_click = Some(Box::new(f));
        self
    }

    pub fn on_bounds(mut self, f: impl Fn(Bounds<Pixels>, &mut App) + 'static) -> Self {
        self.on_bounds = Some(Box::new(f));
        self
    }

    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Box::new(f));
        self
    }

    /// `f` receives where the pointer holds the tab, from its top left corner.
    pub fn on_drag<T: Clone + 'static>(
        mut self,
        data: T,
        f: impl Fn(Point<Pixels>, &mut Window, &mut App) -> Entity<TabDragPreview> + 'static,
    ) -> Self {
        self.drag_refinement = Some(Box::new(move |el: Stateful<Div>| {
            el.on_drag(data, move |_, grip, window, cx| f(grip, window, cx))
                // Where the window cannot follow the pointer outside (Wayland), the drag
                // goes on through the system, taken by Oxyde's other windows only.
                .external_drag_payload(|_: &T, _, _| {
                    Some(ExternalDragPayload::Private {
                        mime: SharedString::new_static(TAB_DRAG_MIME),
                    })
                })
        }));
        self
    }

    pub fn with_dragging(mut self, dragging: bool) -> Self {
        self.is_dragging = dragging;
        self
    }
}

impl IntoElement for Tab {
    type Element = ViewElement<Self>;

    fn into_element(self) -> Self::Element {
        ViewElement::new(self)
    }
}

impl RenderOnce for Tab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *cx.theme();
        let (text_color, bg_color) = if self.selected {
            (theme.text, theme.tab_active)
        } else {
            (theme.text_muted, theme.header)
        };

        let mut container = div()
            .id(self.id.clone())
            .relative()
            .h(crate::ui::style::TAB_BAR_HEIGHT)
            .w_full()
            .flex_none()
            .bg(bg_color)
            .flex()
            .items_center()
            .text_color(text_color)
            .text_size(rems(0.8125))
            .font_weight(crate::ui::style::DEFAULT_FONT_WEIGHT)
            .when(!self.selected, |tab| {
                tab.hover(|style| style.bg(theme.hover))
            })
            .group("tab");

        if let Some(path) = self.tooltip_path {
            let state = window.use_keyed_state(
                SharedString::from(format!("tab-path-bounds-{:?}", self.id)),
                cx,
                |_, _| std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default())),
            );
            let bounds = state.read(cx).clone();
            container = container
                .native_tooltip(crate::ui::components::tooltip::Tooltip::fixed_path(
                    path,
                    bounds.clone(),
                ))
                .child(
                    canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
                        .absolute()
                        .left_0()
                        .top_0()
                        .size_full(),
                );
        }

        if let Some(on_click) = self.on_click {
            container = container
                .on_mouse_down(MouseButton::Left, move |_, window, cx| on_click(window, cx));
        }

        // The press stays on the tab, even one that cannot close: the bar's middle
        // click opens a tab, and a press here released beside it must not.
        container = container.on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation());

        // Closing waits for the release on the same tab, so dragging away cancels it.
        if let Some(on_middle_click) = self.on_middle_click {
            container = container.on_aux_click(move |event, window, cx| {
                if event.is_middle_click() {
                    on_middle_click(window, cx)
                }
            });
        }

        if let Some(on_right_click) = self.on_right_click {
            container = container.on_mouse_down(MouseButton::Right, move |e, window, cx| {
                // The tab bar's own menu is for its blank area.
                cx.stop_propagation();
                on_right_click(window, cx, e.position)
            });
        }

        if let Some(refinement) = self.drag_refinement {
            container = refinement(container);
        }

        // The ghost carries the tab; its slot stays empty for the others to fill.
        container = container.when(self.is_dragging, |s| s.opacity(0.0));

        container = match self.position {
            TabPosition::First => {
                if self.selected {
                    container.border_r(rems(0.0625)).border_color(theme.border)
                } else {
                    container
                        .border_r(rems(0.0625))
                        .border_b(rems(0.0625))
                        .border_color(theme.border)
                }
            }
            TabPosition::Last => container
                .border_r(rems(0.0625))
                .when(!self.selected, |s| s.border_b(rems(0.0625)))
                .border_color(theme.border),
            TabPosition::Middle => container
                .border_r(rems(0.0625))
                .when(!self.selected, |s| s.border_b(rems(0.0625)))
                .border_color(theme.border),
        };

        container = container.child(
            div()
                .flex()
                .w_full()
                .items_center()
                .pl(LEADING_PADDING)
                .pr(if self.on_close.is_some() {
                    rem_pixels(rems(0.25))
                } else {
                    rem_pixels(rems(1.25))
                })
                .gap(GAP)
                .when_some(self.icon, |s, icon| {
                    s.child(icon.render(theme.text, &theme))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(self.label.clone()),
                )
                .when_some(self.on_close, |s, on_close| {
                    s.child(
                        div()
                            .id((self.id.clone(), "close"))
                            .flex_none()
                            .when(!self.selected, |button| {
                                button
                                    .opacity(0.0)
                                    .group_hover("tab", |style| style.opacity(1.0))
                            })
                            .size(rems(1.5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(rems(0.25))
                            .hover(|st: StyleRefinement| st.bg(theme.tab_close_hover))
                            // The press stays on the button: it neither selects nor drags the tab.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                (on_close)(window, cx);
                            })
                            .child(
                                svg()
                                    .path("icons/x.svg")
                                    .size(rems(0.875))
                                    .text_color(theme.text)
                                    .group_hover("tab", |st| st.text_color(theme.text)),
                            ),
                    )
                }),
        );

        // Tabs listed again later (scroll, restart of the view) must not flash again.
        if let Some(started) = self
            .opened_at
            .filter(|started| started.elapsed() < OPENING_FLASH_DURATION)
        {
            let duration = OPENING_FLASH_DURATION;
            let accent = theme.accent;
            container = container.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .with_animation(
                        SharedString::from(format!("tab-flash-{:?}-{started:?}", self.id)),
                        Animation::new(duration),
                        move |overlay, progress| {
                            // GPUI also supplies the final frame immediately for reduced motion.
                            let fade = if progress >= 1.0 {
                                0.0
                            } else {
                                (1.0 - started.elapsed().as_secs_f32() / duration.as_secs_f32())
                                    .clamp(0.0, 1.0)
                            };
                            // Squared: the slope reaches zero with the opacity, so the fade ends
                            // on the tab's own color without a visible step.
                            overlay.bg(accent.opacity(0.5 * fade * fade))
                        },
                    ),
            );
        }

        if let Some(on_bounds) = self.on_bounds {
            container = container.child(
                canvas(
                    |bounds, _, _| bounds,
                    move |_, bounds, _, cx| {
                        on_bounds(bounds, cx);
                    },
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            );
        }

        container
    }
}
