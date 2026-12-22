//! The application's type filters, offered in a menu of the footer's form. The
//! filter shown decides which files the list offers and goes back with the choice.
use super::content_types;
use super::menus::FooterMenu;
use super::ChooserForm;
use crate::ui::workspace::admission::names_mime_types;
use gpui::*;
use oxyde_platform_api::models::FileEntry;

impl ChooserForm {
    /// Hands the window's tab what the request lets it show, which it filters again.
    pub(super) fn apply_admission(&mut self, cx: &mut Context<Self>) {
        let admission = std::sync::Arc::new(self.admission.clone());
        let window = self.window_handle.window_id();
        let _ = self.owner.update(cx, |owner, cx| {
            owner.set_chooser_admission(window, admission, cx)
        });
    }

    /// The window listed `files`: when a filter names MIME types, those not known yet
    /// are read by batches after the list shows, the list filtered again after each.
    pub(super) fn listed(&mut self, files: std::sync::Arc<Vec<FileEntry>>, cx: &mut Context<Self>) {
        if self.directory || !self.filters.iter().any(names_mime_types) {
            return;
        }
        let (known, mut pending) = self.type_cache.split(&files);
        if *self.admission.content_types != known {
            self.admission.content_types = std::sync::Arc::new(known);
            self.apply_admission(cx);
        }
        // Dropped with the next listing, the batches stop.
        self.typing = Some(cx.spawn(async move |this, cx| {
            while !pending.is_empty() {
                let batch: Vec<_> = pending
                    .drain(..pending.len().min(content_types::BATCH))
                    .collect();
                let typed = cx
                    .background_spawn(async move { content_types::read(batch) })
                    .await;
                let Ok(()) = this.update(cx, |this, cx| {
                    this.type_cache.remember(&typed);
                    let types = std::sync::Arc::make_mut(&mut this.admission.content_types);
                    types.extend(typed.into_iter().map(|((path, _), mime)| (path, mime)));
                    this.apply_admission(cx);
                }) else {
                    return;
                };
            }
        }));
    }

    pub(super) fn set_type_filter(&mut self, position: usize, cx: &mut Context<Self>) {
        if self.type_filter != Some(position) && position < self.filters.len() {
            self.type_filter = Some(position);
            self.admission.types = self.filters.get(position).cloned();
            self.apply_admission(cx);
        }
    }

    /// Whether the footer offers the type filters: not when the application gives
    /// none, or when it asks for folders, which filters leave alone.
    pub(super) fn shows_type_filter(&self) -> bool {
        !self.directory
            && self
                .type_filter
                .is_some_and(|filter| filter < self.filters.len())
    }

    /// The filter shown and the menu of the others.
    pub(super) fn render_type_filter(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shows_type_filter() {
            return None;
        }
        let label = self.filters.get(self.type_filter?)?.name.clone();
        let focus = self.footer.types.clone();
        Some(self.render_menu(FooterMenu::Types, label, &focus, true, window, cx))
    }
}
