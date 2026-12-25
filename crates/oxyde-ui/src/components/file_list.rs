mod card_body;
mod cloud_status;
mod details;
mod details_row;
mod filter_status;
mod filters;
mod grid;
mod grid_card;
mod grid_scroll;
mod group_header;
pub(crate) mod headers;
mod item_menu;
mod presentation;
mod scroll_top;
mod selection_button;
mod status_bar;
mod thumbnails;

use cloud_status::cloud_status_icon;
pub(crate) use cloud_status::cloud_status_message;
pub(crate) use filter_status::hidden_button;
pub(crate) use filters::{
    bounds, filter_entries_from, filter_facets, filter_summary, FilterEntry, FilterFacets,
};
pub(crate) use group_header::badge;
pub(crate) use presentation::{
    file_type_display, file_type_label, network_category, network_entry,
};
pub(crate) use thumbnails::clear_grid_thumbnails;

use crate::app::OxydeApp;
use crate::i18n::I18nContext;
use crate::scale::rem_pixels;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

use crate::style::STATUS_BAR_HEIGHT;
fn status_bar_height() -> f32 {
    rem_pixels(STATUS_BAR_HEIGHT).as_f32()
}

pub(crate) fn protected_folder_message(
    message: SharedString,
    theme: &crate::theme::OxydeTheme,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(rems(1.0))
        .px(rems(1.0))
        .text_color(theme.text_muted)
        .child(
            svg()
                .path("icons/ban.svg")
                .size(rems(3.5))
                .text_color(theme.text_muted),
        )
        .child(
            div()
                .text_size(rems(0.8125))
                .text_align(TextAlign::Center)
                .child(message),
        )
}

/// Vertical rail placement (top, height) matching the measured list viewport,
/// relative to the container recorded in `list_bounds`.
fn measured_rail(view: &OxydeApp, pane_id: &str, scroll: &ScrollHandle) -> Option<(f32, f32)> {
    let list = scroll.bounds();
    let container = view.list_bounds.get(pane_id)?;
    let top = list.origin.y.as_f32() - container.origin.y;
    // Clip to the visible container: the list may overflow below its padded parent.
    let height = list.size.height.as_f32().min(container.size.height - top);
    (height > 0.0).then_some((top, height))
}

pub fn render_file_list(
    view: &OxydeApp,
    pane_id: String,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let p_id_cap = pane_id.clone();
    let theme = *cx.theme();
    let language = cx.i18n().language();
    let pane = view.state.layout.find_pane(&pane_id).expect("pane exists");
    if pane.active_tab().view_mode.cards().is_some() {
        return grid::render_grid_file_list(view, pane_id, handle, cx).into_any_element();
    }
    details::render_details_file_list(view, pane_id, handle, p_id_cap, theme, language, pane, cx)
}
