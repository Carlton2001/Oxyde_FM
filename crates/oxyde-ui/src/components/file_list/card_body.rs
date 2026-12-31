//! What a card shows, inside the frame `grid_card` draws and wires: the grid's icon
//! above the name and the type, or a tile's icon beside the name, the type and a
//! detail line. Measures come from `style::cards`, which the hit tests also read.
use super::card_face::{GridFace, TileFace, TileLead, CHEVRON_SIZE, TILE_GAP};
use super::cloud_status::{sized_cloud_status_icon, status_glyph};
use super::label_area::LabelArea;
use super::presentation::{
    drag_handle, file_type_display, network_category, network_entry, selection_checkbox,
    size_loading, SELECTION_CHECKBOX_TARGET_SIZE, SIZE_LOADING_WIDTH,
};
use super::thumbnails::render_grid_thumbnail;
use crate::app::OxydeApp;
use crate::components::icons::{file_glyph, render_file_icon, FileGlyph};
use crate::elements::checkbox::CHECKBOX_SIZE;
use crate::elements::painted::{painted, Line, ListFonts};
use crate::i18n::{I18nContext, Message};
use crate::style::HIDDEN_OPACITY;
use crate::style::{
    CardLayout, CardSpec, CARD_BORDER, CARD_DETAIL_HEIGHT, CARD_NAME_HEIGHT, GRID_CARD_GAP,
    GRID_CARD_PADDING_X, GRID_CARD_PADDING_Y, TILE_PADDING_X,
};
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::{CloudStatus, FileEntry};

mod picture;
pub(super) use picture::picture;

/// The radius of `rounded_md`, which the card and its name's overlay share.
const CARD_RADIUS: Rems = rems(0.375);
/// Inset of the checkbox and cloud badge, measured from their card corners.
pub(super) const GRID_CARD_CONTROL_INSET: Rems = rems(0.375);
/// Lines a long name takes in its overlay before it is cut.
const NAME_OVERLAY_LINES: usize = 4;
const GRID_NAME_SIZE: Rems = rems(0.75);
const GRID_KIND_SIZE: Rems = rems(0.625);
const TILE_TEXT_SIZE: Rems = rems(0.6875);

pub(super) struct CardBody<'a> {
    pub(super) file: &'a FileEntry,
    pub(super) found_in: Option<String>,
    pub(super) path: String,
    pub(super) name: String,
    pub(super) is_dir: bool,
    pub(super) has_subdirectories: bool,
    pub(super) is_selected: bool,
    pub(super) h: Entity<OxydeApp>,
    pub(super) pid: String,
    pub(super) icon: crate::components::icons::IconType,
    pub(super) editing_view: Option<Entity<crate::components::input::TextInput>>,
    pub(super) theme: OxydeTheme,
    pub(super) fonts: ListFonts,
    /// Where the card's own element paints its icon and its name.
    pub(super) area: LabelArea,
    pub(super) loading_size: bool,
    pub(super) provisional_size: bool,
    pub(super) show_grid_thumbnails: bool,
    pub(super) use_system_icons: bool,
    pub(super) show_checkboxes: bool,
    /// The whole name shows over the cards below: the card is hovered or selected alone.
    pub(super) expanded: bool,
    /// The card's border and fills, which the name's overlay continues.
    pub(super) border: Hsla,
    pub(super) fill: Hsla,
    pub(super) pane_fill: Hsla,
}

impl CardBody<'_> {
    fn dimmed(&self) -> bool {
        self.file.is_hidden || self.file.is_system
    }

    fn shade(&self, color: Hsla) -> Hsla {
        if self.dimmed() {
            color.opacity(HIDDEN_OPACITY)
        } else {
            color
        }
    }

    fn shows_thumbnail(&self) -> bool {
        self.show_grid_thumbnails
            && !self.is_dir
            && super::thumbnails::supports_thumbnail(self.file)
    }

    /// The icon where the card paints it itself, rather than `media`.
    fn painted_icon(&self) -> Option<FileGlyph> {
        let own = self.use_system_icons || self.loading_size || self.shows_thumbnail();
        (!own).then(|| {
            file_glyph(&self.path, self.icon, &self.theme).shaded(|color| self.shade(color))
        })
    }

    /// What stands under the name: the type, or the folder of a file found, which its icon
    /// does not tell.
    fn kind(&self, cx: &App) -> String {
        if let Some(folder) = &self.found_in {
            folder.clone()
        } else if network_entry(self.file) {
            network_category(self.file, cx.i18n())
        } else if self.file.is_dir {
            cx.i18n().text(Message::FileTypeFolder).to_uppercase()
        } else {
            file_type_display(self.file, cx.i18n())
        }
    }

    /// The thumbnail, else the icon, centered; dimmed while the folder's size is measured.
    fn media(&self, spec: CardSpec) -> Div {
        let picture = if self.shows_thumbnail() {
            render_grid_thumbnail(
                self.file,
                &self.pid,
                self.icon,
                self.theme,
                self.use_system_icons,
                spec,
            )
            .into_any_element()
        } else {
            render_file_icon(
                self.path.clone(),
                self.icon,
                spec.icon,
                &self.theme,
                self.use_system_icons,
                true,
            )
        };
        div()
            .relative()
            .when(self.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.loading_size, |icon| icon.opacity(0.3))
                    // Only the picture drags: the area around it selects. A flex wrapper
                    // keeps the thumbnail's own box: in block flow, a portrait image's
                    // height followed its aspect ratio past the card.
                    .child(drag_handle(div().flex().child(picture), &self.h)),
            )
            .when(self.loading_size, |area| {
                area.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(size_loading(&self.path, self.theme.accent)),
                )
            })
    }

    fn chevron(&self) -> Option<Hsla> {
        self.has_subdirectories
            .then(|| self.shade(self.theme.text.opacity(0.5)))
    }

    /// The name, or the rename field in its place; a click on the selected name renames.
    fn name(&self) -> AnyElement {
        if let Some(editing_view) = self.editing_view.clone() {
            return editing_view.into_any_element();
        }
        let h = self.h.clone();
        let path = self.path.clone();
        let is_dir = self.is_dir;
        drag_handle(div(), &self.h)
            // Within the card's own identifier, which already names the path.
            .id("rename-name")
            .child(self.name.clone())
            .on_click(move |event, window, cx| {
                h.update(cx, |this, cx| {
                    this.handle_slow_rename_click(path.clone(), is_dir, event, window, cx)
                });
            })
            .into_any_element()
    }

    /// The type under the name, in the grid at `size`.
    fn kind_line(&self, kind: String, size: Rems) -> Line {
        let line = Line::new(kind, size, self.shade(self.kind_color())).height(CARD_DETAIL_HEIGHT);
        if self.found_in.is_some() {
            line.cut_middle()
        } else {
            line
        }
    }

    fn kind_color(&self) -> Hsla {
        if self.provisional_size {
            self.theme.accent
        } else {
            self.theme.text_muted
        }
    }
}

/// The grid card: its icon area, the name on one line, cut in the middle so the
/// extension stays, and the type. Expanded, the whole name and the type show in an
/// overlay that runs past the card's bottom in its colors.
pub(super) fn grid(
    card: Stateful<Div>,
    body: CardBody<'_>,
    layout: CardLayout,
    cx: &App,
) -> Stateful<Div> {
    let spec = layout.spec();
    let kind = body.kind(cx);
    let editing = body.editing_view.clone();
    let expanded = body.expanded && editing.is_none();
    let shown = !expanded && editing.is_none();
    let icon = body.painted_icon();
    let drawn = icon.is_some();
    let face = GridFace {
        spec,
        icon,
        chevron: body.chevron(),
        name: shown.then(|| {
            Line::new(
                body.name.clone(),
                GRID_NAME_SIZE,
                body.shade(body.theme.text),
            )
            .height(CARD_NAME_HEIGHT)
            .cut_middle()
        }),
        named: editing.is_none(),
        kind: (!expanded).then(|| body.kind_line(kind.clone(), GRID_KIND_SIZE)),
    };
    let area = body.area.clone();
    let name_top = rems(GRID_CARD_PADDING_Y.0 + spec.media.0 + GRID_CARD_GAP.0);
    // Inside the card's horizontal padding, from `top`.
    let across = |top: Rems, height: Rems| {
        div()
            .absolute()
            .top(top)
            .left(GRID_CARD_PADDING_X)
            .right(GRID_CARD_PADDING_X)
            .h(height)
    };
    card.when(!drawn, |card| {
        card.child(across(GRID_CARD_PADDING_Y, spec.media).child(body.media(spec).size_full()))
    })
    .child(painted(body.fonts.clone(), move |card, painting| {
        face.place(card, &area, painting)
    }))
    .when_some(body.file.cloud_status, |card, status| {
        let bottom = spec.media.0 + 2.0 * GRID_CARD_PADDING_Y.0 - GRID_CARD_CONTROL_INSET.0;
        card.child(
            div()
                .absolute()
                .left(GRID_CARD_CONTROL_INSET)
                .top(rems(bottom - SELECTION_CHECKBOX_TARGET_SIZE.0))
                .size(SELECTION_CHECKBOX_TARGET_SIZE)
                .flex()
                .items_center()
                .justify_center()
                .when(body.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
                .child(
                    sized_cloud_status_icon(status, &body.theme, CHECKBOX_SIZE)
                        .when(status != CloudStatus::AlwaysAvailable, |icon| {
                            icon.rounded_full().bg(body.theme.badge_surface)
                        }),
                ),
        )
    })
    .when_some(editing, |card, editing_view| {
        card.child(
            across(name_top, CARD_NAME_HEIGHT)
                .line_height(CARD_NAME_HEIGHT)
                .text_center()
                .text_size(GRID_NAME_SIZE)
                .text_color(body.theme.text)
                .overflow_hidden()
                .when(body.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
                .child(editing_view),
        )
    })
    .when(expanded, |card| {
        card.child(crate::elements::overlay::clipped_overlay(name_overlay(
            &body, name_top, kind,
        )))
    })
}

/// The name wrapped over several lines and the type, where the card shows them. The
/// fill only starts near the card's bottom, so the card's own fills (size bar
/// included) stay visible under the text and the overlay continues them below.
fn name_overlay(body: &CardBody<'_>, top: Rems, kind: String) -> impl IntoElement {
    let content =
        CARD_NAME_HEIGHT.0 + GRID_CARD_GAP.0 + CARD_DETAIL_HEIGHT.0 + GRID_CARD_PADDING_Y.0;
    let fill = div()
        .absolute()
        .top(rems(content - CARD_RADIUS.0))
        .left_0()
        .right_0()
        .bottom(rems(-CARD_BORDER.0))
        .rounded_b(CARD_RADIUS)
        .bg(body.pane_fill)
        .child(
            div()
                .size_full()
                .rounded_b(CARD_RADIUS)
                .bg(body.fill)
                .border_l(CARD_BORDER)
                .border_r(CARD_BORDER)
                .border_b(CARD_BORDER)
                .border_color(body.border),
        );
    div()
        .absolute()
        .top(top)
        .left(rems(-CARD_BORDER.0))
        .right(rems(-CARD_BORDER.0))
        .px(rems(CARD_BORDER.0 + GRID_CARD_PADDING_X.0))
        .pb(GRID_CARD_PADDING_Y)
        .flex()
        .flex_col()
        .items_center()
        .gap(GRID_CARD_GAP)
        .child(fill)
        .child(
            div()
                .relative()
                .w_full()
                .line_height(CARD_NAME_HEIGHT)
                .text_center()
                .text_size(GRID_NAME_SIZE)
                .text_color(body.theme.text)
                .line_clamp(NAME_OVERLAY_LINES)
                // GPUI cuts a middle ellipsis to a single line, even with several allowed.
                .text_ellipsis()
                .when(body.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
                .child(body.name.clone()),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(CARD_DETAIL_HEIGHT)
                .line_height(CARD_DETAIL_HEIGHT)
                .text_center()
                .text_size(GRID_KIND_SIZE)
                .text_color(body.kind_color())
                .text_ellipsis()
                .when(body.found_in.is_some(), |line| line.text_ellipsis_middle())
                .overflow_hidden()
                .when(body.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
                .child(kind),
        )
}

/// The tile: the checkbox, the icon, then the name, the size with the modification
/// date and the type, and the chevron of a folder holding folders.
pub(super) fn tile(
    card: Stateful<Div>,
    body: CardBody<'_>,
    layout: CardLayout,
    cx: &App,
) -> Stateful<Div> {
    let spec = layout.spec();
    let editing = body.editing_view.clone();
    let icon = body.painted_icon();
    let drawn = icon.is_some();
    let muted = body.shade(body.theme.text_muted);
    let detail = |text: String, color: Hsla| {
        Line::new(text, TILE_TEXT_SIZE, color)
            .height(CARD_DETAIL_HEIGHT)
            .tabular()
    };
    let (lead, last) = tile_details(&body, detail, muted, cx);
    let loading = matches!(lead, Some(TileLead::Dots(_)));
    let face = TileFace {
        spec,
        checkbox: body.show_checkboxes,
        icon,
        chevron: body.chevron(),
        name: editing.is_none().then(|| {
            Line::new(body.name.clone(), rems(0.8125), body.shade(body.theme.text))
                .height(CARD_NAME_HEIGHT)
                .cut_middle()
        }),
        status: body
            .file
            .cloud_status
            .filter(|_| editing.is_none())
            .map(|status| status_glyph(status, &body.theme).shaded(|color| body.shade(color))),
        lead,
        point: detail("•".into(), muted),
        detail: last,
        kind: body.kind_line(body.kind(cx), TILE_TEXT_SIZE),
    };
    let area = body.area.clone();
    let checkbox = body.show_checkboxes.then(|| {
        selection_checkbox(
            body.is_selected,
            body.path.clone(),
            body.pid.clone(),
            body.h.clone(),
            body.theme,
        )
    });
    // Over the painted lines, in the place they leave.
    let lines = (loading || editing.is_some()).then(|| {
        let name = div().w_full().h(CARD_NAME_HEIGHT);
        let detail = || div().h(CARD_DETAIL_HEIGHT).flex().items_center();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .when(body.dimmed(), |d| d.opacity(HIDDEN_OPACITY))
            .child(name.when_some(editing, |name, editing_view| {
                name.line_height(CARD_NAME_HEIGHT)
                    .text_size(rems(0.8125))
                    .text_color(body.theme.text)
                    .overflow_hidden()
                    .child(editing_view)
            }))
            .child(detail().when(loading, |line| {
                line.child(size_loading(&body.path, body.theme.accent))
            }))
            .child(detail())
    });
    let elements = checkbox.is_some() || lines.is_some() || !drawn;
    card.child(painted(body.fonts.clone(), move |card, painting| {
        face.place(card, &area, painting)
    }))
    // Laid out as the painted parts are, which leave these their places.
    .when(elements, |card| {
        card.child(
            div()
                .absolute()
                .inset_0()
                .px(TILE_PADDING_X)
                .flex()
                .items_center()
                .gap(TILE_GAP)
                .children(checkbox)
                .child(if drawn {
                    div().size(spec.media).flex_none()
                } else {
                    body.media(spec).size(spec.media).flex_none()
                })
                .children(lines)
                .when(body.has_subdirectories, |tile| {
                    tile.child(div().w(CHEVRON_SIZE).flex_none())
                }),
        )
    })
}

/// The size, measured or being measured for a folder, then the modification date;
/// a network entry shows where it is.
fn tile_details(
    body: &CardBody<'_>,
    line: impl Fn(String, Hsla) -> Line,
    muted: Hsla,
    cx: &App,
) -> (Option<TileLead>, Line) {
    let file = body.file;
    if network_entry(file) {
        let location = file
            .network_details
            .as_ref()
            .map(|details| details.location.clone())
            .unwrap_or_default();
        return (None, line(location, muted));
    }
    let lead = if body.loading_size {
        Some(TileLead::Dots(SIZE_LOADING_WIDTH))
    } else if file.is_dir && !file.is_calculated {
        None
    } else if file.is_dir && file.size == 0 {
        let empty = cx.i18n().text(Message::FolderSizeEmpty).to_string();
        Some(TileLead::Size(line(empty, muted)))
    } else {
        let language = cx.i18n().language();
        let size = crate::format::format_size(file.size, file.is_dir, file.is_calculated, language);
        let color = if body.provisional_size {
            body.shade(body.theme.accent)
        } else {
            muted
        };
        Some(TileLead::Size(line(size, color)))
    };
    let date = crate::format::format_date(file.modified, crate::format::date_format(cx));
    (lead, line(date, muted))
}
