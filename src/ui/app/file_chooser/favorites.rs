//! The favorites in the places, copies of the main sidebar's (`sidebar/favorite_row.rs`):
//! the Favorites entry folds them, here on its own, and a missing favorite shows
//! unavailable and opens nothing.
use super::{FileChooserWindow, Place};
use crate::ui::components::sidebar::favorite_row::{INDENT, UNAVAILABLE_OPACITY};
use crate::ui::components::tooltip::hover::SharedTooltipExt;
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::paths::paths_match;
use crate::ui::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;

impl FileChooserWindow {
    /// The rows the favorites take: their entry, and themselves when unfolded.
    pub(super) fn favorite_rows(&self) -> usize {
        match self.places.favorites.len() {
            0 => 0,
            count if self.favorites_expanded => count + 1,
            _ => 1,
        }
    }

    /// The Favorites entry, then the favorites when unfolded.
    pub(super) fn render_favorites(
        &self,
        owner: Option<&Entity<super::OxydeApp>>,
        height: Rems,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.places.favorites.is_empty() {
            return Vec::new();
        }
        let name = cx.i18n().text(Message::SidebarFavorites).to_string();
        let expanded = self.favorites_expanded;
        let header = div()
            .id("file-chooser-favorites")
            .w_full()
            .h(height)
            .px_3()
            .flex()
            .items_center()
            .hover(move |s| s.bg(theme.hover))
            .when_some(owner.cloned(), |d, owner| {
                d.shared_tooltip(
                    owner,
                    super::sidebar::REGION,
                    "favorites".to_string(),
                    cx,
                    Tooltip::text(name.clone()),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.favorites_expanded = !this.favorites_expanded;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w_4()
                    .h_4()
                    .mr_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        svg()
                            .path(if expanded {
                                "icons/chevron-down.svg"
                            } else {
                                "icons/chevron-right.svg"
                            })
                            .size_full()
                            .text_color(theme.text),
                    ),
            )
            .child(
                div()
                    .w_4()
                    .h_4()
                    .mr_2()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(svg().path("icons/star.svg").size_4().text_color(theme.text)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .into_any_element();
        let mut rows = vec![header];
        if expanded {
            rows.extend(
                self.places
                    .favorites
                    .iter()
                    .enumerate()
                    .map(|(index, place)| {
                        self.render_favorite(index, place, owner, height, theme, cx)
                    }),
            );
        }
        rows
    }

    fn render_favorite(
        &self,
        index: usize,
        place: &Place,
        owner: Option<&Entity<super::OxydeApp>>,
        height: Rems,
        theme: OxydeTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = place.path.clone();
        let missing = place.missing;
        let is_sel = !missing && paths_match(&self.folder, &path);
        let hov_bg = if is_sel {
            theme.selection_hover
        } else {
            theme.hover
        };
        let name = place.label.clone();
        let tooltip = if missing {
            Tooltip::with_meta(
                name.clone(),
                format!(
                    "{path}\n{}",
                    cx.i18n().text(Message::SidebarFavoriteMissing)
                ),
            )
        } else {
            Tooltip::with_meta(name.clone(), path.clone())
        };
        div()
            .id(("file-chooser-favorite", index))
            .w_full()
            .h(height)
            .pl(rems(0.75) + INDENT)
            .pr_3()
            .flex()
            .items_center()
            .when(name.starts_with('.') && !missing, |d| d.opacity(0.75))
            .when(missing, |d| d.opacity(UNAVAILABLE_OPACITY))
            .relative()
            .when(is_sel, |d| {
                d.bg(theme.selected).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(rems(0.1875))
                        .bg(theme.accent),
                )
            })
            .when(!missing, |d| d.hover(move |s| s.bg(hov_bg)))
            .when_some(owner.cloned(), |d, owner| {
                d.shared_tooltip(
                    owner,
                    super::sidebar::REGION,
                    format!("favorite:{path}"),
                    cx,
                    tooltip,
                )
            })
            .when(!missing, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.show_folder(path.clone(), cx)),
                )
            })
            .child(
                div()
                    .w_4()
                    .h_4()
                    .mr_2()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        svg()
                            .path("icons/star.svg")
                            .size_4()
                            .text_color(theme.accent),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text)
                    .child(name),
            )
            .into_any_element()
    }
}
