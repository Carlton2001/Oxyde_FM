use super::{Coller, Copier, Couper, OxydeApp, ToastKind};
use crate::i18n::Message;
use gpui::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// Whose turn it is on the clipboard.
#[derive(Default)]
pub(crate) struct Gate {
    turn: tokio::sync::Mutex<()>,
    /// The copies and cuts that failed. A paste asked before one failed is dropped: it
    /// would take what an earlier one left.
    failed: AtomicU64,
}

impl Gate {
    pub(crate) async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn.lock().await
    }

    /// Told during the turn of the copy.
    pub(crate) fn copy_failed(&self) {
        self.failed.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn failed_copies(&self) -> u64 {
        self.failed.load(Ordering::Relaxed)
    }
}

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
            if !matches!(result, Ok(Ok(_))) {
                gate.copy_failed();
            }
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

    /// Whether Paste does something in `folder`, listed by the pane `pane_id`: files are
    /// held, or an image where one can be written.
    pub(crate) fn offers_paste(&self, pane_id: &str, folder: &str) -> bool {
        self.clipboard_has_files || (self.clipboard_has_image && self.takes_image(pane_id, folder))
    }

    /// Whether a menu, built once, dims Paste in `folder` (Linux): only when the clipboard
    /// is known to hold nothing for it, never on doubt.
    pub(crate) fn menu_dims_paste(&self, pane_id: &str, folder: &str) -> bool {
        !self.clipboard_unknown && !self.offers_paste(pane_id, folder)
    }

    /// As `menu_dims_paste`, for Paste Into Folder, on a folder that takes changes.
    pub(crate) fn menu_dims_paste_into(&self) -> bool {
        !self.clipboard_unknown && !self.clipboard_has_files && !self.clipboard_has_image
    }

    /// Takes what the clipboard offers Paste from the types it announced, asking nobody
    /// (Linux): when they change, and before a menu is built. Unknown ones leave what was
    /// last known.
    pub(crate) fn note_clipboard(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "windows"))]
        {
            let types = cx.clipboard_types();
            self.clipboard_unknown = types.is_none();
            let Some(types) = types else { return };
            let clipboard = crate::platform::platform().file_clipboard();
            let files = clipboard.has_file_format()
                || clipboard
                    .external_files_types()
                    .iter()
                    .any(|mime_type| cx.clipboard_offers(mime_type));
            let image = super::pasted_image::offers_image(&types);
            if (self.clipboard_has_files, self.clipboard_has_image) != (files, image) {
                self.clipboard_has_files = files;
                self.clipboard_has_image = image;
                cx.notify();
            }
        }
        #[cfg(target_os = "windows")]
        let _ = cx;
    }

    /// As New file, except on a phone and in an archive. Without disk access.
    fn takes_image(&self, pane_id: &str, folder: &str) -> bool {
        !folder.starts_with("search://")
            && !Self::location_is_virtual(folder)
            && !crate::paths::is_network_place(folder)
            && !crate::platform::platform().is_portable_path(folder)
            && self
                .state
                .find_pane(pane_id)
                .is_some_and(|pane| pane.active_tab().archive_root.is_none())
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
        #[cfg(not(target_os = "windows"))]
        let source = cx.clipboard_source().map(Into::into);
        #[cfg(target_os = "windows")]
        let source = crate::platform::platform().file_clipboard();
        self.paste_from(source, target_dir, as_link, cx);
    }

    /// Paste, `source` being the clipboard as it stands: GPUI's on Linux.
    pub(super) fn paste_from(
        &mut self,
        #[cfg(not(target_os = "windows"))] source: Option<std::sync::Arc<dyn ClipboardSource>>,
        #[cfg(target_os = "windows")] source: &'static dyn crate::platform::FileClipboard,
        target_dir: String,
        as_link: bool,
        cx: &mut Context<Self>,
    ) {
        if target_dir.starts_with("search://")
            || target_dir == "trash://"
            || self.refuses_writes(&target_dir)
        {
            return;
        }
        #[cfg(target_os = "windows")]
        let text = None;
        // Under X11 the worker reads the text: GPUI's read would wait for the owner here,
        // and reads an image before any text.
        #[cfg(not(target_os = "windows"))]
        let read_on_worker = source.is_some()
            && crate::platform::platform()
                .file_clipboard()
                .interface_reads_block();
        #[cfg(not(target_os = "windows"))]
        let text = {
            // Another application's clipboard is never read here: the interface would wait
            // as long as its owner does not answer. Its files are read on the worker below.
            let system = if read_on_worker || foreign_clipboard(cx) {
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
        let tab_id = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().id.clone())
            .unwrap_or_default();
        let origin = self.reporting_window();
        let failed_copies = gate.failed_copies();
        cx.spawn(async move |this, cx| {
            // A copy or cut asked before this paste finishes writing first.
            let turn = gate.lock().await;
            if gate.failed_copies() != failed_copies {
                return;
            }
            let target = target_dir.clone();
            #[cfg(not(target_os = "windows"))]
            let held = source.clone().filter(|_| read_on_worker);
            let result = tokio::task::spawn_blocking(move || {
                #[cfg(target_os = "windows")]
                let clipboard = source;
                #[cfg(not(target_os = "windows"))]
                let clipboard = crate::platform::platform().file_clipboard();
                #[cfg(not(target_os = "windows"))]
                let text = match held {
                    Some(source) => super::pasted_image::text(&*source),
                    None => text,
                };
                let files = clipboard.get_files(text)?;
                // Files Oxyde cannot read go through the system's own Paste.
                let handed =
                    files.0.is_empty() && !as_link && clipboard.paste_with_system(&target)?;
                Ok::<_, String>((files, handed))
            })
            .await;
            // A copy or cut need not wait for the image to be read.
            drop(turn);
            // No file from the file clipboard: on Linux the files the clipboard's types
            // offer, else the image it holds, which is written as one.
            #[cfg(target_os = "windows")]
            let source = (!as_link).then_some(source);
            if let Some(source) = source
                .filter(|_| matches!(&result, Ok(Ok(((paths, _), false))) if paths.is_empty()))
            {
                let target = target_dir.clone();
                let offered = tokio::task::spawn_blocking(move || {
                    let platform = crate::platform::platform();
                    let refused = platform.is_portable_path(&target)
                        || oxyde_core::utils::archive::resolve_virtual_path(std::path::Path::new(
                            &target,
                        ))
                        .is_some();
                    #[cfg(target_os = "windows")]
                    let offered = super::pasted_image::read(source, refused);
                    #[cfg(not(target_os = "windows"))]
                    let offered = super::pasted_image::read(
                        &*source,
                        platform.file_clipboard(),
                        (!as_link).then_some(refused),
                    );
                    offered
                })
                .await;
                let _ = this.update(cx, |this, cx| {
                    this.reporting_from(origin, |this| {
                        this.paste_clipboard_content(
                            offered, tab_id, target_dir, as_link, origin, cx,
                        )
                    })
                });
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.reporting_from(origin, |this| match result {
                    Ok(Ok(((paths, _), _))) if as_link => this.link_pasted(paths, target_dir, cx),
                    Ok(Ok(((paths, is_cut), _))) if !paths.is_empty() => {
                        if is_cut {
                            this.execute_file_move(paths, target_dir, cx);
                        } else {
                            this.execute_file_copy(paths, target_dir, cx);
                        }
                    }
                    Ok(Ok(_)) => {}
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
                })
            });
        })
        .detach();
    }

    /// What the clipboard held beyond the file clipboard's files, or why it was not
    /// pasted.
    fn paste_clipboard_content(
        &mut self,
        offered: Result<Result<super::pasted_image::Offered, Message>, tokio::task::JoinError>,
        tab_id: String,
        target_dir: String,
        as_link: bool,
        origin: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        use super::pasted_image::Offered;
        use crate::i18n::I18nContext;
        #[cfg(target_os = "windows")]
        let _ = as_link;
        let detail = match offered {
            Ok(Ok(Offered::Image(item))) => {
                return self.create_item_in(tab_id, target_dir, item, origin, cx)
            }
            #[cfg(not(target_os = "windows"))]
            Ok(Ok(Offered::Files(paths, _))) if as_link => {
                return self.link_pasted(paths, target_dir, cx)
            }
            #[cfg(not(target_os = "windows"))]
            Ok(Ok(Offered::Files(paths, true))) => {
                return self.execute_file_move(paths, target_dir, cx)
            }
            #[cfg(not(target_os = "windows"))]
            Ok(Ok(Offered::Files(paths, false))) => {
                return self.execute_file_copy(paths, target_dir, cx)
            }
            Ok(Ok(Offered::Nothing)) => return,
            Ok(Err(message)) => cx.i18n().text(message).to_string(),
            Err(error) => error.to_string(),
        };
        self.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
    }
}

/// The text entry's metadata of files Oxyde offers; GPUI's Wayland clipboard reads "cut".
const COPIED: &str = "copy";
const CUT: &str = "cut";

/// The paths as text, and as files for the platforms whose GPUI clipboard offers them.
fn files_item(paths: &[String], text: String, cut: bool) -> ClipboardItem {
    use oxyde_core::utils::path_text::decode;
    let metadata = if cut { CUT } else { COPIED };
    ClipboardItem {
        entries: vec![
            ClipboardEntry::String(ClipboardString {
                text,
                metadata: Some(metadata.into()),
            }),
            ClipboardEntry::ExternalPaths(ExternalPaths(
                paths.iter().map(|path| decode(path)).collect(),
            )),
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
                .map(|path| oxyde_core::utils::path_text::encode(path))
                .collect(),
        ),
        _ => None,
    })
}
