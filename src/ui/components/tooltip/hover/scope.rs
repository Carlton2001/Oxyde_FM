use crate::ui::app::OxydeApp;
use gpui::{App, Entity, WeakEntity, Window};

/// Continuity stays inside one region; moving to another restarts the delay.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum HoverRegion {
    Files(String),
    DirectoryTree,
    /// The entries of the collapsed sidebar.
    Rail,
    /// A group of controls in a secondary window, named by its caller.
    Controls(&'static str),
}

#[derive(Clone)]
pub(super) struct Scope {
    pub(super) tag: String,
    pub(super) owner: WeakEntity<OxydeApp>,
    pub(super) region: HoverRegion,
}

impl Scope {
    pub(super) fn new(owner: &Entity<OxydeApp>, region: &HoverRegion, cx: &App) -> Option<Self> {
        let app = owner.read(cx);
        let tag = match region {
            HoverRegion::Files(pane) => {
                let tab = app.state.layout.find_pane(pane)?.active_tab();
                format!("{:?}|{pane}|{}|{}", owner.entity_id(), tab.id, tab.path)
            }
            HoverRegion::DirectoryTree => {
                if app.sidebar_collapsed {
                    return None;
                }
                format!("{:?}|directory-tree", owner.entity_id())
            }
            HoverRegion::Rail => {
                if !app.sidebar_collapsed {
                    return None;
                }
                format!("{:?}|rail", owner.entity_id())
            }
            HoverRegion::Controls(name) => format!("{:?}|controls|{name}", owner.entity_id()),
        };
        Some(Self {
            tag,
            owner: owner.downgrade(),
            region: region.clone(),
        })
    }

    pub(super) fn same_region(&self, other: &Self) -> bool {
        self.owner.entity_id() == other.owner.entity_id() && self.region == other.region
    }

    /// A menu of pinned folders or favorites is open: it stands for its button's tooltip,
    /// so the sidebar entry the pointer reaches next shows its own at once.
    pub(super) fn menu_open(&self, cx: &App) -> bool {
        matches!(self.region, HoverRegion::Rail | HoverRegion::DirectoryTree)
            && self
                .owner
                .upgrade()
                .is_some_and(|owner| owner.read(cx).shown_place_menu().is_some())
    }

    /// The session can show now: it still holds, and its window is active.
    pub(super) fn valid(&self, window: &Window, cx: &App) -> bool {
        self.holds(window, cx) && active(window, cx)
    }

    /// The session still applies to its region, whatever the window's activation.
    pub(super) fn holds(&self, window: &Window, cx: &App) -> bool {
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        let app = owner.read(cx);
        // A menu hides them as the controls' (`NativeTooltipExt`), but the pinned folders' and
        // favorites' menus, which hand over to the entries' tooltips.
        if (crate::ui::components::popup::covers_tooltips(window, cx) && !self.menu_open(cx))
            || app.drag_target.is_some()
            || app.file_drag_origin.is_some()
            || cx.has_active_drag()
            || !window.is_window_hovered()
        {
            return false;
        }
        Self::new(&owner, &self.region, cx).is_some_and(|current| current.tag == self.tag)
    }
}

/// The window looks active, as the backdrop tells it: its own open menu holds the keyboard
/// without making it inactive, and on Wayland the keyboard coming back once that menu closes
/// leaves it activated. Elsewhere that return takes a moment: a pending tooltip waits for it.
pub(super) fn active(window: &Window, cx: &App) -> bool {
    window.is_window_activated() || crate::ui::components::popup::has_interactive_menu(window, cx)
}
