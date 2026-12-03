//! The network in the file chooser, as Nautilus's offers it: the sidebar's Network
//! place lists the neighborhood and the recent servers, a server lists its shares, and
//! a share opens once mounted, with the credentials its server asks for prompted over
//! this window, at its local path, as the main window's `remote.rs` opens it. Nothing
//! listed by address can be chosen: only the folders of a mounted share.
use super::selection::Kept;
use super::{FileChooserWindow, Listing};
use crate::ui::app::dialog_windows::DialogKind;
use crate::ui::app::OxydeApp;
use crate::ui::i18n::Message;
use gpui::*;
use oxyde_lib::platform::{RemoteError, RemoteLocation};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// The sidebar's Network place, the main window's path for it.
pub(super) const NEIGHBORHOOD: &str = "__network_vincinity__";

/// The neighborhood, a server, or a location GVfs lists by its URI: browsed, not chosen.
pub(super) fn is_network_location(path: &str) -> bool {
    path == NEIGHBORHOOD
        || oxyde_lib::commands::io::is_network_server(path)
        || oxyde_lib::platform::platform().is_remote_uri(path)
}

impl FileChooserWindow {
    /// Whether the folder open is listed by address, where nothing can be chosen.
    pub(super) fn in_network(&self) -> bool {
        is_network_location(&self.folder)
    }

    /// Whether the folder open must be connected to before it is listed, as the main
    /// window's `request_tab_files` decides it.
    pub(super) fn needs_connection(&self) -> bool {
        oxyde_lib::platform::platform().is_remote_uri(&self.folder)
            && !self.browsable.contains(&self.folder)
    }

    /// Mounts the location open, then lists it at its local path, or by its URI when
    /// it has none. Dismissed, the folder left opens again with the location selected.
    pub(super) fn connect(&mut self, keep: Kept, cx: &mut Context<Self>) {
        let uri = self.folder.clone();
        let Some(owner) = self.owner.upgrade() else {
            self.listing = Listing::Failed(Message::RemoteConnectFailed);
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.connection = Some(cancel.clone());
        let over = Some(self.window_handle);
        self.listing_task = Some(cx.spawn(async move |this, cx| {
            let result =
                crate::ui::app::remote::connect(&owner, cx, uri.clone(), cancel, over).await;
            let _ = this.update(cx, |this, cx| {
                // Left meanwhile: the connection was abandoned.
                if this.folder != uri {
                    return;
                }
                this.connection = None;
                match result {
                    Ok(RemoteLocation::Local(path)) => {
                        this.folder = oxyde_lib::utils::path_text::encode(&path);
                        this.list_folder(keep, cx);
                        this.follow_tree(cx);
                    }
                    Ok(RemoteLocation::Browse(_)) => {
                        this.browsable.insert(uri);
                        this.list_folder(keep, cx);
                    }
                    // As Nautilus stays where the user was.
                    Err(RemoteError::Cancelled) => {
                        this.folder = this
                            .back
                            .pop()
                            .or_else(|| {
                                dirs::home_dir().map(|home| home.to_string_lossy().into_owned())
                            })
                            .unwrap_or_default();
                        this.list_folder(Kept::path(uri), cx);
                        this.follow_tree(cx);
                    }
                    Err(error) => {
                        log::warn!("The file chooser cannot connect to {uri}: {error}");
                        this.listing = Listing::Failed(Message::RemoteConnectFailed);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The connection in progress gives up, its credentials prompt with it.
    pub(super) fn abandon_connection(&mut self, cx: &mut App) {
        if let Some(cancel) = self.connection.take() {
            let _ = self
                .owner
                .update(cx, |owner, _| owner.abandon_connection(&cancel));
        }
    }

    /// The credentials prompt of this window's connection opens over it, once the
    /// main window holds it; the main window's own prompts stay over the main window.
    pub(super) fn open_remote_login(
        &self,
        owner: &Entity<OxydeApp>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let over = owner
            .read(cx)
            .remote_login
            .as_ref()
            .and_then(|login| login.over);
        if over == Some(self.window_handle) {
            owner.update(cx, |owner, cx| {
                owner.ensure_dialog_window(DialogKind::RemoteLogin, window, cx)
            });
        }
    }
}

#[cfg(test)]
#[path = "tests/network.rs"]
mod tests;
