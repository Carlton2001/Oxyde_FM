//! Update checks and installation from GitHub releases.
use super::*;
use oxyde_lib::systems::updates::{self, Update};

/// Delay before the automatic check, so startup work keeps the network and disk.
const AUTOMATIC_CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    Idle,
    Checking,
    Current,
    Available(Update),
    Downloading,
    Failed,
}

impl OxydeApp {
    pub(super) fn set_main_window(&mut self, window: AnyWindowHandle) {
        self.main_window = Some(window);
    }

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
        if !manual && self.update_status != UpdateStatus::Idle {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(updates::check)
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = this.update(cx, |this, cx| this.finish_update_check(result, manual, cx));
        })
        .detach();
    }

    fn finish_update_check(
        &mut self,
        result: Result<Option<Update>, String>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_status = match result {
            Ok(Some(update)) => {
                // Announce each version once; portable copies are updated by hand.
                if !manual
                    && !oxyde_lib::app_paths::is_portable()
                    && self.config.last_notified_update.as_deref() != Some(update.version.as_str())
                {
                    self.config.last_notified_update = Some(update.version.clone());
                    self.save_preferences(cx);
                    self.toast(
                        ToastKind::Success,
                        Message::UpdateAvailableToast,
                        update.version.clone(),
                        0,
                        cx,
                    );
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
        // The installer closes Oxyde, which would cut unfinished operations short.
        if !updates_by_hand() && self.file_ops.operation_counts().1 > 0 {
            self.toast(
                ToastKind::Error,
                Message::UpdateWaitsForOperations,
                String::new(),
                0,
                cx,
            );
            return;
        }
        if updates_by_hand() {
            self.open_external_item(update.manual_download().into(), cx);
            return;
        }
        self.update_status = UpdateStatus::Downloading;
        cx.notify();
        let update_again = update.clone();
        cx.spawn(async move |this, cx| {
            let downloaded = tokio::task::spawn_blocking(move || updates::download(&update))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            // An operation started during the download would be cut short at the close.
            let busy = downloaded.is_ok()
                && this
                    .read_with(cx, |this, _| this.file_ops.operation_counts().1 > 0)
                    .unwrap_or(true);
            if busy {
                if let Ok(setup) = &downloaded {
                    let setup = setup.clone();
                    tokio::task::spawn_blocking(move || updates::discard(&setup));
                }
                let _ = this.update(cx, |this, cx| {
                    this.update_status = UpdateStatus::Available(update_again);
                    this.toast(
                        ToastKind::Error,
                        Message::UpdateWaitsForOperations,
                        String::new(),
                        0,
                        cx,
                    );
                    cx.notify();
                });
                return;
            }
            let result = match downloaded {
                Ok(setup) => tokio::task::spawn_blocking(move || updates::launch(&setup))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string())),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.close_for_update(update_again, cx),
                Err(error) => {
                    log::warn!("Update installation failed: {error}");
                    this.update_status = UpdateStatus::Failed;
                    this.toast(ToastKind::Error, Message::UpdateFailedToast, error, 0, cx);
                }
            });
        })
        .detach();
    }

    /// Setup waits for nothing: close normally so preferences and session are saved. When the
    /// close is refused (exit confirmation), the update is offered again instead of staying
    /// "Downloading" while the installer waits.
    fn close_for_update(&mut self, update: Update, cx: &mut Context<Self>) {
        let (Some(window), Some(handle)) = (self.main_window, self.handle.clone()) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let quits = handle.update(cx, |view, cx| view.may_quit(window, cx));
                if quits {
                    crate::ui::components::title_bar::close_main_window_now(
                        &handle,
                        "update installation",
                        window,
                        cx,
                    );
                } else {
                    handle.update(cx, |view, cx| {
                        view.update_status = UpdateStatus::Available(update);
                        cx.notify();
                    });
                }
            });
        });
    }
}

/// Whether this copy checks for releases at all; the About page shows its row only then.
pub(crate) fn receives_updates() -> bool {
    oxyde_lib::platform::platform().installation() != oxyde_lib::platform::Installation::Unmanaged
}

/// Portable copies and system packages download releases; the user installs them.
pub(crate) fn updates_by_hand() -> bool {
    oxyde_lib::app_paths::is_portable()
        || matches!(
            oxyde_lib::platform::platform().installation(),
            oxyde_lib::platform::Installation::Package { .. }
        )
}
