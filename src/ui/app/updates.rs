//! Update checks and installation from GitHub releases.
use super::*;
use crate::ui::services::Release;
use std::sync::Arc;

/// Delay before the automatic check, so startup work keeps the network and disk.
const AUTOMATIC_CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone)]
pub(crate) enum UpdateStatus {
    Idle,
    Checking,
    Current,
    Available(Arc<dyn Release>),
    Downloading,
    Failed,
}

impl OxydeApp {
    /// Check once per session, shortly after startup.
    pub(crate) fn schedule_update_check(&mut self, cx: &mut Context<Self>) {
        if !receives_updates() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOMATIC_CHECK_DELAY).await;
            let _ = this.update(cx, |this, cx| this.check_for_updates(false, cx));
        })
        .detach();
    }

    pub(crate) fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading
        ) {
            return;
        }
        // A silent automatic check never replaces a result the user already sees.
        if !manual && !matches!(self.update_status, UpdateStatus::Idle) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        cx.notify();
        let updates = self.updates.clone();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || updates.check())
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = this.update(cx, |this, cx| this.finish_update_check(result, manual, cx));
        })
        .detach();
    }

    fn finish_update_check(
        &mut self,
        result: Result<Option<Arc<dyn Release>>, String>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_status = match result {
            Ok(Some(update)) => {
                // Announced at each start until installed; portable copies are updated by hand.
                if !manual && !oxyde_platform_api::app_paths::is_portable() {
                    self.announce_update(update.version().into(), cx);
                }
                UpdateStatus::Available(update)
            }
            Ok(None) => {
                if manual {
                    UpdateStatus::Current
                } else {
                    UpdateStatus::Idle
                }
            }
            Err(error) => {
                log::warn!("Update check failed: {error}");
                if manual {
                    UpdateStatus::Failed
                } else {
                    UpdateStatus::Idle
                }
            }
        };
        cx.notify();
    }

    /// Install the available update, or open its download for a portable copy or a package.
    pub(crate) fn install_update(&mut self, cx: &mut Context<Self>) {
        let UpdateStatus::Available(update) = self.update_status.clone() else {
            return;
        };
        if !updates_by_hand() {
            if let Some(waits) = self.update_waits_for() {
                self.toast(ToastKind::Error, waits, String::new(), 0, cx);
                return;
            }
        }
        if updates_by_hand() {
            self.open_external_item(update.manual_download().into(), cx);
            self.dismiss_update_announcement(cx);
            return;
        }
        self.update_status = UpdateStatus::Downloading;
        cx.notify();
        let update_again = update.clone();
        let updates = self.updates.clone();
        cx.spawn(async move |this, cx| {
            let downloaded = tokio::task::spawn_blocking(move || update.download())
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            // An operation started, or a dialog opened, during the download.
            let busy = downloaded
                .is_ok()
                .then(|| {
                    this.read_with(cx, |this, _| this.update_waits_for())
                        .unwrap_or(Some(Message::UpdateWaitsForOperations))
                })
                .flatten();
            if let Some(waits) = busy {
                if let Ok(setup) = &downloaded {
                    let setup = setup.clone();
                    tokio::task::spawn_blocking(move || updates.discard(&setup));
                }
                let _ = this.update(cx, |this, cx| {
                    this.update_status = UpdateStatus::Available(update_again);
                    this.toast(ToastKind::Error, waits, String::new(), 0, cx);
                    cx.notify();
                });
                return;
            }
            let result = match downloaded {
                Ok(setup) => tokio::task::spawn_blocking(move || updates.launch(&setup))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string())),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.close_for_update(update_again, cx),
                Err(error) => {
                    log::warn!("Update installation failed: {error}");
                    this.update_status = UpdateStatus::Failed;
                    this.dismiss_update_announcement(cx);
                    this.toast(ToastKind::Error, Message::UpdateFailedToast, error, 0, cx);
                }
            });
        })
        .detach();
    }

    /// What the installer, which closes Oxyde, must wait for: unfinished operations,
    /// which the close would cut short, or a file chooser, which keeps Oxyde running
    /// while the application asking waits for its answer.
    fn update_waits_for(&self) -> Option<Message> {
        if self.unfinished_operations() > 0 {
            Some(Message::UpdateWaitsForOperations)
        } else if self.chooser_open() {
            Some(Message::UpdateWaitsForChooser)
        } else {
            None
        }
    }

    /// Setup waits for nothing: close normally so preferences and session are saved. When the
    /// close is refused (exit confirmation), the update is offered again instead of staying
    /// "Downloading" while the installer waits.
    fn close_for_update(&mut self, update: Arc<dyn Release>, cx: &mut Context<Self>) {
        let (Some(window), Some(handle)) = (self.active_main_window(), self.handle.clone()) else {
            return;
        };
        cx.defer(move |cx| {
            let quits = window
                .update(cx, |_, window, cx| {
                    handle.update(cx, |view, cx| view.may_quit(window, cx))
                })
                .unwrap_or(false);
            if quits {
                super::main_windows::lifecycle::close_all(&handle, "update installation", cx);
            } else {
                handle.update(cx, |view, cx| {
                    view.update_status = UpdateStatus::Available(update);
                    cx.notify();
                });
            }
        });
    }
}

/// Whether this copy checks for releases at all; the About page shows its row only then.
pub(crate) fn receives_updates() -> bool {
    crate::ui::platform::platform().installation() != crate::ui::platform::Installation::Unmanaged
}

/// Portable copies and system packages download releases; the user installs them.
pub(crate) fn updates_by_hand() -> bool {
    oxyde_platform_api::app_paths::is_portable()
        || matches!(
            crate::ui::platform::platform().installation(),
            crate::ui::platform::Installation::Package { .. }
        )
}
