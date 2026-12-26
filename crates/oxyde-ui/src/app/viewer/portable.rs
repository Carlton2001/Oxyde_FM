//! Files of a phone or a camera without a path (Windows): the Viewer copies them to the
//! computer, then shows the copy.
use super::{content::Content, Viewer};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::portable_previews::Awaited;
use gpui::*;
use oxyde_fs::commands::portable::{preview_copy, VIEWED_BYTES};
use oxyde_platform_api::models::FileEntry;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// From this size, about half a second, the wait shows how far the copy is.
const COUNTED: u64 = 16 * 1024 * 1024;

pub(super) struct Copying {
    copied: Arc<AtomicU64>,
    size: u64,
}

impl Copying {
    /// None for a short copy, or before its first bytes.
    fn percent(&self) -> Option<u64> {
        let copied = self.copied.load(Ordering::Relaxed);
        (self.size >= COUNTED && copied > 0).then(|| (copied * 100 / self.size).min(100))
    }
}

/// Whether the Viewer shows the file through a copy.
pub(super) fn has_copy(file: &FileEntry) -> bool {
    use crate::components::icons::{
        get_preview_type, PreviewType, AUDIO_EXTENSIONS, VIDEO_EXTENSIONS,
    };
    let extension = super::media_overlay::file_extension(&file.name);
    !file.is_dir
        && file.size <= VIEWED_BYTES
        && (get_preview_type(&file.name) != PreviewType::None
            || AUDIO_EXTENSIONS.contains(extension.as_str())
            || VIDEO_EXTENSIONS.contains(extension.as_str())
            || super::content::is_document(&file.name))
        && crate::portable_previews::on_device(&file.path)
}

impl Viewer {
    /// Shows `file` once copied. Leaving it before gives up the copy.
    pub(super) fn load_copy(&mut self, file: &FileEntry, cx: &mut Context<Self>) {
        let generation = self.generation;
        let (path, copied) = (file.path.clone(), Arc::new(AtomicU64::new(0)));
        let awaited = Awaited::default();
        let (cancel, counted) = (awaited.cancel(), copied.clone());
        let work = self.load_work(move || preview_copy(&path, VIEWED_BYTES, cancel, &counted));
        self.replace_content(Content::Loading, cx);
        self.copying = Some(Copying {
            copied,
            size: file.size,
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let _awaited = awaited;
            let mut work = std::pin::pin!(work);
            let copy = loop {
                let tick = cx.background_executor().timer(Duration::from_millis(200));
                match futures::future::select(work.as_mut(), std::pin::pin!(tick)).await {
                    futures::future::Either::Left((copy, _)) => break copy,
                    futures::future::Either::Right(_) => {
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            return;
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = None;
                this.copying = None;
                match copy {
                    Ok((copy, _completion)) => {
                        this.copy = Some(oxyde_core::utils::path_text::encode(&copy));
                        this.load_shown(cx);
                    }
                    Err(error) => {
                        log::warn!("Viewer could not copy the file of a device: {error}");
                        this.replace_content(Content::Unavailable, cx);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Where the shown file can be read: in its copy, for one of a device.
    pub(super) fn readable_path(&self) -> Option<String> {
        let file = || self.file.as_ref().map(|file| file.path.clone());
        self.copy.clone().or_else(file)
    }

    pub(super) fn loading_message(&self, cx: &App) -> SharedString {
        match self.copying.as_ref().and_then(Copying::percent) {
            Some(percent) => {
                let mut args = FluentArgs::new();
                args.set("percent", percent);
                cx.i18n().text_with_args(Message::ViewerCopying, &args)
            }
            None => cx.i18n().text(Message::ViewerLoading),
        }
    }
}

#[cfg(test)]
#[path = "tests/portable.rs"]
mod tests;
