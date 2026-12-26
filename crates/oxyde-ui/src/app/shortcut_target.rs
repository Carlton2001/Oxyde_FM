//! "Open file location" of a Windows shortcut: Oxyde shows the target itself, where the
//! Windows command opens a File Explorer window.

use super::OxydeApp;
use gpui::*;
use oxyde_platform_api::models::WinMenuItem;

fn names_target_location(paths: &[String], entry: &WinMenuItem, background: bool) -> bool {
    let verb = entry.verb.as_deref().unwrap_or_default();
    !background && paths.len() == 1 && verb.eq_ignore_ascii_case("opencontaining")
}

impl OxydeApp {
    /// Shows the target of the shortcut in the active pane when `entry` is the command that
    /// does so; false for another command. `otherwise` runs the Windows command, for a
    /// target that is no file or is gone, which Windows explains.
    pub(super) fn show_shortcut_target(
        &mut self,
        paths: &[String],
        entry: &WinMenuItem,
        background: bool,
        otherwise: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        if !names_target_location(paths, entry, background) {
            return false;
        }
        self.context_menus.clear();
        let shortcut = std::path::PathBuf::from(&paths[0]);
        let pane = self.state.active_pane_id.clone();
        cx.spawn(async move |this, cx| {
            let target = tokio::task::spawn_blocking(move || {
                let target = crate::platform::platform().shortcut_info(&shortcut)?.target;
                let path = std::path::Path::new(&target);
                (path.is_absolute() && path.parent().is_some() && path.exists()).then_some(target)
            });
            let target = target.await.ok().flatten();
            let _ = this.update(cx, |this, cx| match target {
                Some(target) => this.reveal_item(&pane, target, cx),
                None => otherwise(this, cx),
            });
        })
        .detach();
        true
    }
}

#[cfg(test)]
#[path = "shortcut_target/tests/verb.rs"]
mod tests;
