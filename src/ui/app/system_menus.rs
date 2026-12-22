//! What Oxyde lists outside its window: the favorite and pinned folders under its
//! taskbar button, and itself in the menus of the system's folders. The platform
//! decides where each applies; this only says what, in the user's language, each time
//! it changes.
use super::OxydeApp;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::paths::paths_match;
use crate::ui::platform::TaskbarMenu;
use gpui::Context;
use oxyde_platform_api::models::QuickAccessItem;

/// The favorites found present, then the pinned folders that are not among them, as the
/// sidebar names them. Places that are not folders have no path to start Oxyde on and
/// are left to the platform to drop.
fn taskbar_folders(
    favorites: &[QuickAccessItem],
    missing: &std::collections::HashSet<String>,
    pinned: &[QuickAccessItem],
) -> (Vec<(String, String)>, Vec<(String, String)>) {
    let favorites: Vec<(String, String)> = favorites
        .iter()
        .filter(|item| !missing.contains(&item.path))
        .map(|item| (item.name.clone(), item.path.clone()))
        .collect();
    let pinned = pinned
        .iter()
        .filter(|item| !item.name.is_empty())
        .filter(|item| {
            !favorites
                .iter()
                .any(|(_, path)| paths_match(path, &item.path))
        })
        .map(|item| (item.name.clone(), item.path.clone()))
        .collect();
    (favorites, pinned)
}

impl OxydeApp {
    fn taskbar_menu(&self, cx: &Context<Self>) -> TaskbarMenu {
        let i18n = cx.i18n();
        let (favorites, pinned) = taskbar_folders(
            &self.places.favorites.items,
            &self.places.favorites.missing,
            &self.places.pinned_items,
        );
        TaskbarMenu {
            favorites_category: i18n.text(Message::SidebarFavorites).to_string(),
            favorites,
            pinned_category: i18n.text(Message::SidebarPinned).to_string(),
            pinned,
            new_window: i18n.text(Message::NewWindow).to_string(),
        }
    }

    /// Tells the system, off the UI thread. Called when the pinned folders or the
    /// default for folders change, and at start.
    pub(crate) fn refresh_system_menus(&mut self, cx: &mut Context<Self>) {
        let menu = self.taskbar_menu(cx);
        let label = cx.i18n().text(Message::ShellOpenInOxyde).to_string();
        cx.spawn(async move |_, _| {
            let _ = tokio::task::spawn_blocking(move || {
                let platform = crate::ui::platform::platform();
                platform.set_taskbar_menu(&menu);
                platform.refresh_folder_menus(&label);
            })
            .await;
        })
        .detach();
    }

    /// Rewrites only the taskbar menu, off the UI thread: the favorites changed, or
    /// some went missing or came back.
    pub(crate) fn refresh_taskbar_menu(&mut self, cx: &mut Context<Self>) {
        let menu = self.taskbar_menu(cx);
        cx.spawn(async move |_, _| {
            let _ = tokio::task::spawn_blocking(move || {
                crate::ui::platform::platform().set_taskbar_menu(&menu);
            })
            .await;
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "system_menus/tests/taskbar.rs"]
mod tests;
