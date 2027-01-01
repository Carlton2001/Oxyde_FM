//! Unlocking encrypted volumes: Oxyde asks the password of one opened from the sidebar
//! (Linux), and Windows asks BitLocker's in a window of its own.
use super::password_prompt::{PasswordAsker, PasswordPrompt};
use super::*;
use crate::components::input::{TextInput, TextInputOptions};
use crate::platform::{PasswordForm, PasswordSave, UnmountedVolume, VeraCryptOptions, VolumeError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(crate) struct VolumePasswordPrompt {
    pub volume: UnmountedVolume,
    pub field: PasswordPrompt,
    /// How long to keep the password, and the focus of the choice, where it can be kept.
    pub save: Option<(PasswordSave, FocusHandle)>,
    pub veracrypt: Option<VeraCryptFields>,
    then: AfterMount,
    /// The pane active at the request, where the volume opens.
    pane: String,
    /// Tells a running attempt that nobody waits for it any more.
    cancelled: Arc<AtomicBool>,
}

pub(crate) struct VeraCryptFields {
    pub pim: Entity<TextInput>,
    /// Kept as typed, as `PasswordPrompt::value`.
    typed_pim: String,
    pub hidden: bool,
    pub hidden_focus: FocusHandle,
}

impl VolumePasswordPrompt {
    /// The typed PIM, 0 when there is none; `None` while it is not a number.
    pub(crate) fn pim(&self) -> Option<u32> {
        let typed = self
            .veracrypt
            .as_ref()
            .map_or("", |fields| fields.typed_pim.trim());
        if typed.is_empty() {
            return Some(0);
        }
        typed.parse().ok()
    }
}

pub(crate) const ASKER: PasswordAsker = PasswordAsker {
    prompt: |app| app.volume_password.as_mut().map(|prompt| &mut prompt.field),
    answer: OxydeApp::answer_volume_password,
};

impl OxydeApp {
    /// Asks the password of a locked volume over the main window, then unlocks it and opens it
    /// as `then` says in `pane`.
    pub(super) fn ask_volume_password(
        &mut self,
        volume: UnmountedVolume,
        form: PasswordForm,
        then: AfterMount,
        pane: String,
        cx: &mut Context<Self>,
    ) {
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
                        save: (form.saving).then(|| (PasswordSave::Never, cx.focus_handle())),
                        veracrypt: (form.veracrypt).then(|| VeraCryptFields {
                            pim: pim_input(window, cx),
                            typed_pim: String::new(),
                            hidden: false,
                            hidden_focus: cx.focus_handle(),
                        }),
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

    pub(crate) fn set_volume_password_save(&mut self, save: PasswordSave, cx: &mut Context<Self>) {
        if let Some((kept, _)) =
            (self.volume_password.as_mut()).and_then(|prompt| prompt.save.as_mut())
        {
            *kept = save;
            cx.notify();
        }
    }

    pub(crate) fn toggle_hidden_volume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(fields) =
            (self.volume_password.as_mut()).and_then(|prompt| prompt.veracrypt.as_mut())
        {
            fields.hidden = !fields.hidden;
            window.focus(&fields.hidden_focus, cx);
            cx.notify();
        }
    }

    /// Space and the arrows, on the choices beside the password; false leaves the key.
    pub(crate) fn press_volume_password_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(prompt) = &self.volume_password else {
            return false;
        };
        if let Some((save, focus)) = &prompt.save {
            if focus.is_focused(window) {
                let stepped = crate::components::password_save::stepped(*save, key);
                if let Some(save) = stepped {
                    self.set_volume_password_save(save, cx);
                }
                return stepped.is_some();
            }
        }
        let on_hidden = (prompt.veracrypt.as_ref())
            .is_some_and(|fields| fields.hidden_focus.is_focused(window));
        if on_hidden && key == "space" {
            self.toggle_hidden_volume(window, cx);
            return true;
        }
        false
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
        let Some(pim) = prompt.pim() else {
            return;
        };
        let hidden = (prompt.veracrypt.as_ref()).is_some_and(|fields| fields.hidden);
        let options = VeraCryptOptions { pim, hidden };
        prompt.field.checking = true;
        let password = std::mem::take(&mut prompt.field.value);
        let id = prompt.volume.id.clone();
        let mut args = FluentArgs::new();
        args.set(
            "name",
            crate::components::sidebar::volume_row::name(&prompt.volume, cx),
        );
        let keeping = prompt.save.as_ref().map(|(save, _)| Keeping {
            id: id.clone(),
            password: password.clone(),
            save: *save,
            label: (cx.i18n())
                .text_with_args(Message::VolumePasswordLabel, &args)
                .to_string(),
        });
        let (then, pane) = (prompt.then, prompt.pane.clone());
        let cancelled = prompt.cancelled.clone();
        self.mounting_volume = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let given_up = cancelled.clone();
            let result = tokio::task::spawn_blocking(move || {
                let volumes = crate::platform::platform().volumes();
                let path = volumes.unlock(&id, &password, options)?;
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
                if let Some(keeping) = keeping.filter(|_| matches!(result, Ok(Ok(_)))) {
                    this.keep_volume_password(keeping, cx);
                }
                this.finish_mount(result, then, pane, cx);
            });
        })
        .detach();
    }

    /// Keeps the password that opened a volume, or forgets the one it replaces. The volume is
    /// already shown: the system may ask to unlock the keyring first.
    fn keep_volume_password(&mut self, keeping: Keeping, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().volumes().save_password(
                    &keeping.id,
                    &keeping.password,
                    keeping.save,
                    &keeping.label,
                )
            })
            .await;
            let (message, error) = match result {
                Ok(Ok(())) => return,
                Ok(Err(VolumeError::NoSessionKeyring)) => {
                    (Message::VolumePasswordNoSession, String::new())
                }
                Ok(Err(error)) => (Message::VolumePasswordNotSaved, error.to_string()),
                Err(error) => (Message::VolumePasswordNotSaved, error.to_string()),
            };
            let _ = this.update(cx, |this, cx| {
                this.toast(ToastKind::Warning, message, error, 0, cx);
            });
        })
        .detach();
    }

    /// Opens Windows' window for a drive locked by BitLocker, then lists the drive again.
    pub(crate) fn unlock_drive(&mut self, path: &str, cx: &mut Context<Self>) {
        self.context_menus.clear();
        cx.notify();
        let Some(root) = super::drive_watchers::drive_of(path, &self.places.drives)
            .map(|drive| drive.path.clone())
        else {
            return;
        };
        if !self.unlocking_drives.insert(root.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let opened = root.clone();
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform()
                    .volumes()
                    .open_unlock_window(&opened)?;
                Ok::<_, VolumeError>(oxyde_fs::commands::system::get_drives(Some(false)))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.unlocking_drives.remove(&root);
                let error = match result {
                    Ok(Ok(drives)) => {
                        // An ejection under way lists the drives itself once done.
                        if !this.ejecting_drive {
                            this.drive_refresh_epoch = this.drive_refresh_epoch.wrapping_add(1);
                            this.apply_drive_snapshot(drives, cx);
                            // Locked since the last survey, it did not look different.
                            this.renew_returned_drives(&[root], cx);
                            this.reconcile_watchers(cx);
                        }
                        None
                    }
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(error) => Some(error.to_string()),
                };
                if let Some(error) = error {
                    let message = Message::DriveUnlockWindowFailed;
                    this.toast(ToastKind::Error, message, error, 0, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Windows does not tell that a drive was unlocked elsewhere, as in Explorer: they are
    /// looked at again when the user comes back to Oxyde.
    pub(super) fn recheck_locked_drives(&mut self, cx: &mut Context<Self>) {
        if !self.ejecting_drive && self.places.drives.iter().any(|drive| drive.locked) {
            self.request_drive_details(cx);
        }
    }

    /// Looks at the drives again when a listing of `path`, refused by a lock or not, tells
    /// otherwise than their last survey.
    pub(super) fn check_drive_lock(&mut self, path: &str, locked: bool, cx: &mut Context<Self>) {
        let outdated = super::drive_watchers::drive_of(path, &self.places.drives)
            .is_some_and(|drive| drive.locked != locked);
        if outdated && !self.ejecting_drive {
            self.request_drive_details(cx);
        }
    }

    /// Closes the prompt; an attempt still running then changes nothing.
    pub(super) fn dismiss_volume_password(&mut self) {
        if let Some(prompt) = self.volume_password.take() {
            prompt.cancelled.store(true, Ordering::Release);
        }
    }
}

/// A password to keep, and the name the system lists it under.
struct Keeping {
    id: String,
    password: zeroize::Zeroizing<String>,
    save: PasswordSave,
    label: String,
}

fn pim_input(window: &mut Window, cx: &mut Context<OxydeApp>) -> Entity<TextInput> {
    let handle = cx.entity();
    let (change, submit, cancel, menu) = (handle.clone(), handle.clone(), handle.clone(), handle);
    let placeholder = cx.i18n().text(Message::PatternOptional);
    cx.new(|cx| {
        TextInput::new(
            cx,
            placeholder,
            String::new(),
            move |text, _, cx| {
                change.update(cx, |this, cx| {
                    if let Some(fields) =
                        (this.volume_password.as_mut()).and_then(|prompt| prompt.veracrypt.as_mut())
                    {
                        fields.typed_pim = text.to_string();
                        cx.notify();
                    }
                })
            },
            move |window, cx| {
                submit.update(cx, |this, cx| {
                    this.answer_volume_password(false, window, cx)
                })
            },
            move |window, cx| {
                cancel.update(cx, |this, cx| this.answer_volume_password(true, window, cx))
            },
            move |input, selected, point, window, cx| {
                menu.update(cx, |this, cx| {
                    this.open_text_context_menu(input, selected, point, window, cx)
                })
            },
            TextInputOptions::default(),
            window,
        )
    })
}
