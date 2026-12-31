//! The cards and group headers of a pane, in the grid, the tiles or the gallery: what they
//! share is gathered once per frame.
use super::grid_card::{render_grid_card, GridCardParams};
use super::group_header::render as group_header;
use crate::app::results::ResultFolders;
use crate::app::{CloudBadges, DragTarget, GroupSelection, OxydeApp, ProgramRows};
use crate::date_groups::GroupKey;
use crate::elements::painted::ListFonts;
use crate::i18n::I18nContext;
use crate::style::CardLayout;
use crate::theme::OxydeTheme;
use crate::workspace::{Presentation, SelectionSnapshot, TabState};
use gpui::*;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct Cells<'a> {
    view: &'a OxydeApp,
    tab: &'a TabState,
    pane_id: &'a str,
    handle: Entity<OxydeApp>,
    list_view: EntityId,
    presentation: &'a Presentation,
    layout: CardLayout,
    selection: Rc<SelectionSnapshot>,
    action_target: Option<String>,
    hovered: Option<&'a str>,
    rename_error: Option<SharedString>,
    provisional_sizes: Arc<HashSet<String>>,
    cloud_badges: Arc<CloudBadges>,
    programs: ProgramRows,
    result_folders: Option<ResultFolders>,
    calculating_sizes: bool,
    histogram_total: u64,
    active: bool,
    use_system_icons: bool,
    fonts: ListFonts,
}

/// The slot of a card, its margin included.
#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub(super) width: f32,
    pub(super) height: f32,
    /// A picture of the gallery fills it.
    pub(super) picture: bool,
}

impl<'a> Cells<'a> {
    pub(super) fn new(
        view: &'a OxydeApp,
        tab: &'a TabState,
        pane_id: &'a str,
        handle: Entity<OxydeApp>,
        list_view: EntityId,
        presentation: &'a Presentation,
        layout: CardLayout,
        cx: &App,
    ) -> Self {
        // A single selection shows its whole name, as the card under the pointer does,
        // except while a rectangle selects.
        let selecting = matches!(
            view.drag_target,
            Some(DragTarget::SelectionRectangle { .. })
        );
        Self {
            view,
            tab,
            pane_id,
            handle,
            list_view,
            presentation,
            layout,
            selection: tab.selection_snapshot(),
            action_target: tab.displayed_outline(&presentation.rows),
            hovered: view
                .hovered_card
                .as_ref()
                .filter(|(pane, _)| pane == pane_id && !selecting)
                .map(|(_, path)| path.as_str()),
            rename_error: view.rename_error.map(|message| cx.i18n().text(message)),
            provisional_sizes: tab.folder_sizes.provisional_paths(),
            cloud_badges: view.cloud_badge_snapshot(),
            programs: view.program_rows(),
            result_folders: tab.result_folders(),
            calculating_sizes: tab.size_calculation.is_some()
                || tab.folder_sizes.has_pending()
                || tab.folder_sizes.has_ready(),
            histogram_total: if tab.shows_folder_sizes() {
                presentation.histogram_total
            } else {
                0
            },
            active: view.state.active_pane_id == pane_id,
            use_system_icons: cfg!(target_os = "windows") && view.use_system_icons(),
            fonts: ListFonts::default(),
        }
    }

    pub(super) fn header(&self, group: &GroupKey, count: usize, cx: &mut App) -> AnyElement {
        let members = self.presentation.groups.get(group);
        group_header(
            group.clone(),
            count,
            self.tab.collapsed_groups.contains(group),
            GroupSelection::for_members(
                &self.presentation.files,
                members.map(Vec::as_slice).unwrap_or_default(),
                &self.selection.paths,
            ),
            self.pane_id.to_string(),
            self.handle.clone(),
            crate::style::row_height(),
            self.result_folders.as_ref(),
            cx,
        )
    }

    pub(super) fn card(&self, index: usize, slot: Slot, cx: &mut App) -> Stateful<Div> {
        let selected = &self.selection.paths;
        let file = self.cloud_badges.entry(&self.presentation.files[index]);
        let file = file.as_ref();
        let path = file.path.clone();
        let is_dir = file.is_dir;
        let is_selected = selected.contains(&path);
        let has_subdirectories = is_dir
            && self
                .view
                .folder_has_subdirs
                .get(&path)
                .copied()
                .unwrap_or(false);
        // A drag carries only what the filters show, never a hidden or vanished entry.
        let paths = if is_selected && self.selection.shown.len() > 1 {
            self.selection.shown.clone()
        } else {
            Rc::new(vec![path.clone()])
        };
        let inline_editing =
            self.view.inline_rename && self.view.editing_path.as_deref() == Some(path.as_str());
        render_grid_card(
            GridCardParams {
                file,
                list_view: self.list_view,
                found_in: self
                    .result_folders
                    .as_ref()
                    .map(|folders| folders.of(&path, cx.i18n())),
                name: crate::format::entry_name(file, cx.i18n()),
                is_dir,
                has_subdirectories,
                is_selected,
                is_action_target: self.action_target.as_deref() == Some(path.as_str()),
                h: self.handle.clone(),
                pid: self.pane_id.to_string(),
                paths,
                icon: crate::components::icons::entry_icon(file),
                editing_view: inline_editing
                    .then(|| self.view.editing_view.clone())
                    .flatten(),
                has_rename_error: inline_editing && self.rename_error.is_some(),
                theme: *OxydeTheme::global(cx),
                fonts: self.fonts.clone(),
                calculating_sizes: self.calculating_sizes,
                provisional_size: is_dir
                    && file.is_calculated
                    && self.provisional_sizes.contains(&path),
                histogram_total: self.histogram_total,
                slot,
                active: self.active,
                show_media_previews: self.view.show_media_previews,
                search_results: self.tab.quick_search.is_some(),
                trash_panel: self.tab.path == "trash://",
                programs: &self.programs,
                // What the gallery is for: it shows them whatever the grid does.
                show_grid_thumbnails: self.view.show_grid_thumbnails || self.tab.shows_gallery(),
                use_system_icons: self.use_system_icons,
                show_checkboxes: self.view.show_checkboxes(),
                layout: self.layout,
                expanded: self.hovered == Some(path.as_str())
                    || (is_selected && selected.len() == 1),
                path,
            },
            cx,
        )
    }
}
