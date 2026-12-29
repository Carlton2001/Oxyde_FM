use super::{Coller, Copier, Couper, OxydeApp, ToastKind};
use crate::i18n::Message;
use gpui::*;

impl OxydeApp {
    pub fn on_action_copier(&mut self, _: &Copier, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_copier(cx);
    }

    pub(crate) fn execute_copy_text(&mut self, names_only: bool, cx: &mut Context<Self>) {
        let Some(pane) = self.state.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        let lines = tab
            .filtered_files()
            .iter()
            .filter(|file| tab.selected_paths.contains(&file.path))
            .map(|file| {
                if names_only {
                    file.name.clone()
                } else {
                    file.path.clone()
                }
            })
            .collect::<Vec<_>>();
        // Counted by item: a name may hold a line break.
        let count = lines.len();
        let text = lines.join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.toast(
                ToastKind::Info,
                if names_only {
                    Message::ToastNamesCopied
                } else {
                    Message::ToastPathsCopied
                },
                String::new(),
                count,
                cx,
            );
        }
    }

    pub fn execute_copier(&mut self, cx: &mut Context<Self>) {
        self.copy_files_to_clipboard(false, cx);
    }
    pub fn on_action_couper(&mut self, _: &Couper, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_couper(cx);
    }
    pub fn execute_couper(&mut self, cx: &mut Context<Self>) {
        self.copy_files_to_clipboard(true, cx);
    }
    fn copy_files_to_clipboard(&mut self, cut: bool, cx: &mut Context<Self>) {
        let Some(pane) = self.state.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let paths = pane.active_tab().actionable_selection();
        if paths.is_empty() {
            return;
        }
        // A server or a share by URI holds nothing a paste could read.
        if paths
            .iter()
            .any(|path| crate::paths::is_network_place(path))
        {
            return;
        }
        // Cutting from a read-only location would move nothing: menus hide it, keys do nothing.
        if cut
            && paths
                .iter()
                .any(|path| self.refuses_changes(&self.state.active_pane_id, path))
        {
            return;
        }
        let text = paths.join("\n");
        let offers_files = crate::platform::platform()
            .file_clipboard()
            .interface_offers_files(&paths);
        let item = if offers_files {
            files_item(&paths, text, cut)
        } else {
            ClipboardItem::new_string(text)
        };
        let gate = self.clipboard_gate.clone();
        cx.spawn(async move |this, cx| {
            let _turn = gate.lock().await;
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform()
                    .file_clipboard()
                    .set_files(paths, cut)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                // Applications the platform cannot offer files to receive their paths.
                if matches!(result, Ok(Ok(true))) {
                    cx.write_to_clipboard(item);
                }
                match result {
                    Ok(Ok(_)) => this.toast(
                        ToastKind::Info,
                        if cut {
                            Message::ToastCut
                        } else {
                            Message::ToastCopied
                        },
                        String::new(),
                        0,
                        cx,
                    ),
                    Ok(Err(error)) => {
                        this.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx)
                    }
                    Err(error) => this.toast(
                        ToastKind::Error,
                        Message::ToastFailed,
                        error.to_string(),
                        0,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    pub fn on_action_coller(&mut self, _: &Coller, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_coller(cx);
    }

    pub fn execute_coller(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.state.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let target_dir = pane.active_tab().path.clone();
        if self.refuses_changes(&self.state.active_pane_id, &target_dir) {
            return;
        }
        self.execute_coller_into(target_dir, cx);
    }

    /// Pastes into `target_dir`: the folder shown, or a folder its menu was opened on.
    /// Only the target counts: a writable folder may lie in one the user cannot write.
    pub(crate) fn execute_coller_into(&mut self, target_dir: String, cx: &mut Context<Self>) {
        self.paste_files(target_dir, false, cx);
    }

    /// Paste as link, or Paste shortcut: links in the folder shown to what the clipboard
    /// holds, copied or cut, which stays there.
    pub(crate) fn paste_links(&mut self, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        let Some(tab) = self.state.find_pane(&pane_id).map(|pane| pane.active_tab()) else {
            return;
        };
        let (target_dir, in_archive) = (tab.path.clone(), tab.archive_root.is_some());
        if in_archive
            || !super::new_link::linkable(&target_dir)
            || self.refuses_changes(&pane_id, &target_dir)
        {
            return;
        }
        self.paste_files(target_dir, true, cx);
    }

    fn paste_files(&mut self, target_dir: String, as_link: bool, cx: &mut Context<Self>) {
        if target_dir.starts_with("search://")
            || target_dir == "trash://"
            || self.refuses_writes(&target_dir)
        {
            return;
        }
        #[cfg(target_os = "windows")]
        let text = None;
        #[cfg(not(target_os = "windows"))]
        let text = {
            // Another application's clipboard is never read here: the interface would wait
            // as long as its owner does not answer. Its files are read on the worker below.
            let system = if foreign_clipboard(cx) {
                None
            } else {
                cx.read_from_clipboard()
            };
            // Files another application offers through GPUI come first, as in Zed. Oxyde's
            // own files go through its file clipboard, which knows whether they are cut.
            if let Some(paths) = system
                .as_ref()
                .filter(|item| !own_files(item))
                .and_then(external_paths)
            {
                if as_link {
                    self.create_links_into(paths, target_dir, cx);
                } else {
                    self.execute_file_copy(paths, target_dir, cx);
                }
                return;
            }
            system.and_then(|item| item.text())
        };
        let gate = self.clipboard_gate.clone();
        cx.spawn(async move |this, cx| {
            // A copy or cut asked before this paste finishes writing first.
            let _turn = gate.lock().await;
            let target = target_dir.clone();
            let result = tokio::task::spawn_blocking(move || {
                let clipboard = crate::platform::platform().file_clipboard();
                let files = clipboard.get_files(text)?;
                // Files Oxyde cannot read go through the system's own Paste.
                if files.0.is_empty() && !as_link {
                    clipboard.paste_with_system(&target)?;
                }
                Ok::<_, String>(files)
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Ok((paths, _))) if as_link => this.link_pasted(paths, target_dir, cx),
                Ok(Ok((paths, is_cut))) if !paths.is_empty() => {
                    if is_cut {
                        this.execute_file_move(paths, target_dir, cx);
                    } else {
                        this.execute_file_copy(paths, target_dir, cx);
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => this.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx),
                Err(error) => this.toast(
                    ToastKind::Error,
                    Message::ToastFailed,
                    error.to_string(),
                    0,
                    cx,
                ),
            });
        })
        .detach();
    }
}

/// The text entry's metadata of files Oxyde offers; GPUI's Wayland clipboard reads "cut".
const COPIED: &str = "copy";
const CUT: &str = "cut";

/// The paths as text, and as files for the platforms whose GPUI clipboard offers them.
fn files_item(paths: &[String], text: String, cut: bool) -> ClipboardItem {
    let metadata = if cut { CUT } else { COPIED };
    ClipboardItem {
        entries: vec![
            ClipboardEntry::String(ClipboardString {
                text,
                metadata: Some(metadata.into()),
            }),
            ClipboardEntry::ExternalPaths(ExternalPaths(paths.iter().map(Into::into).collect())),
        ],
    }
}

/// Types GPUI reads from another application's clipboard: text, then images.
#[cfg(not(target_os = "windows"))]
const READ_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

/// Whether Paste can skip GPUI's read of the system clipboard, where the platform reads
/// other applications' files itself (Wayland). Oxyde's own text is needed only while it
/// holds files: GPUI answers it from memory as long as Oxyde owns the clipboard, and
/// another application that took it announces what it offers.
#[cfg(not(target_os = "windows"))]
fn foreign_clipboard(cx: &App) -> bool {
    let clipboard = crate::platform::platform().file_clipboard();
    let files = clipboard.external_files_types();
    if files.is_empty() {
        return false;
    }
    use ImageFormat::*;
    let images = [Png, Jpeg, Webp, Gif, Svg, Bmp, Tiff, Ico, Pnm].map(ImageFormat::mime_type);
    !clipboard.has_file_format()
        || files
            .iter()
            .chain(&READ_TYPES)
            .chain(&images)
            .any(|mime_type| cx.clipboard_offers(mime_type))
}

#[cfg(not(target_os = "windows"))]
fn own_files(item: &ClipboardItem) -> bool {
    item.entries().iter().any(|entry| {
        matches!(entry, ClipboardEntry::String(text) if matches!(text.metadata.as_deref(), Some(COPIED | CUT)))
    })
}

#[cfg(not(target_os = "windows"))]
fn external_paths(item: &ClipboardItem) -> Option<Vec<String>> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => Some(
            paths
                .paths()
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        ),
        _ => None,
    })
}
