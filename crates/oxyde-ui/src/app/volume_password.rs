//! Unlocking encrypted volumes: Oxyde asks the password of one opened from the sidebar.
use super::password_prompt::{PasswordAsker, PasswordPrompt};
use super::*;
use crate::platform::{UnmountedVolume, VolumeError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(crate) struct VolumePasswordPrompt {
    pub volume: UnmountedVolume,
    pub field: PasswordPrompt,
    then: AfterMount,
    /// The pane active at the request, where the volume opens.
    pane: String,
    /// Tells a running attempt that nobody waits for it any more.
    cancelled: Arc<AtomicBool>,
}

pub(crate) const ASKER: PasswordAsker = PasswordAsker {
    prompt: |app| app.volume_password.as_mut().map(|prompt| &mut prompt.field),
    answer: OxydeApp::answer_volume_password,
};

impl OxydeApp {
    /// Asks the password of a locked volume over the main window, then unlocks it and opens it
    /// as `then` says.
    pub(super) fn ask_volume_password(
        &mut self,
        volume: UnmountedVolume,
        then: AfterMount,
        cx: &mut Context<Self>,
    ) {
        let pane = self.state.active_pane_id.clone();
        let Some(window) = self.current_main_window() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.volume_password.is_some() {
                        return;
                    }
                    this.volume_password = Some(VolumePasswordPrompt {
                        volume,
                        field: PasswordPrompt::new(false, ASKER, window, cx),
                        then,
                        pane,
                        cancelled: Default::default(),
                    });
                    cx.notify();
                });
            });
        })
        .detach();
    }

    /// Cancels, or tries the typed password in the background, where deriving the key takes a
    /// second or two. A wrong one keeps the window open.
    pub(crate) fn answer_volume_password(
        &mut self,
        cancel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cancel {
            if self.volume_password.is_some() {
                self.dismiss_volume_password();
                self.context_menus.clear();
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
            return;
        }
        // Another volume is being mounted, or a drive ejected.
        if self.mounting_volume.is_some() || self.ejecting_drive {
            return;
        }
        let Some(prompt) = self
            .volume_password
            .as_mut()
            .filter(|prompt| !prompt.field.checking && !prompt.field.value.is_empty())
        else {
            return;
        };
        prompt.field.checking = true;
        let password = std::mem::take(&mut prompt.field.value);
        let id = prompt.volume.id.clone();
        let (then, pane) = (prompt.then, prompt.pane.clone());
        let cancelled = prompt.cancelled.clone();
        self.mounting_volume = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let given_up = cancelled.clone();
            let result = tokio::task::spawn_blocking(move || {
                let volumes = crate::platform::platform().volumes();
                let path = volumes.unlock(&id, &password)?;
                if given_up.load(Ordering::Acquire) {
                    // Cancelled meanwhile: unmounting locks it again.
                    volumes.unmount(&path)?;
                    return Err(VolumeError::Cancelled);
                }
                Ok(super::drive_watchers::Mounted::survey(path))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                // Nobody waits for it any more: only what the system did is shown.
                if cancelled.load(Ordering::Acquire) {
                    let result = match result {
                        Ok(Ok(mounted)) => Ok(mounted),
                        _ => Err(VolumeError::Cancelled),
                    };
                    this.finish_mount(Ok(result), AfterMount::Stay, pane, cx);
                    return;
                }
                if matches!(result, Ok(Err(VolumeError::WrongPassword))) {
                    this.mounting_volume = None;
                    if let Some(prompt) = &mut this.volume_password {
                        prompt.field.refuse(cx);
                    }
                    cx.notify();
                    return;
                }
                this.dismiss_volume_password();
                this.context_menus.clear();
                if let Some(window) = this.current_main_window() {
                    let focus = this.focus_handle.clone();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| window.focus(&focus, cx));
                    });
                }
                this.finish_mount(result, then, pane, cx);
            });
        })
        .detach();
    }

    /// Closes the prompt; an attempt still running then changes nothing.
    pub(super) fn dismiss_volume_password(&mut self) {
        if let Some(prompt) = self.volume_password.take() {
            prompt.cancelled.store(true, Ordering::Release);
        }
    }
}
