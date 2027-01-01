//! « Format… » in a drive's menu. On Windows a removable volume opens Oxyde's Format
//! window, whose format runs as an operation; other drives open the system's utility
//! (GNOME Disks on Linux, Disk Management on Windows).
mod prompt;

pub(crate) use prompt::{FormatMenu, FormatPrompt, CANCEL, QUICK, SUBMIT, VERIFY};

use super::{OxydeApp, ToastKind};
use crate::components::input::{TextInput, TextInputOptions};
use crate::i18n::Message;
use crate::platform::VolumeError;
use gpui::*;
use oxyde_platform_api::commands::volume_format::{Usage, VolumeUsers};
use oxyde_platform_api::models::DriveInfo;

impl OxydeApp {
    /// Formats a mounted drive whose actions offer `format`.
    pub(crate) fn format_drive(&mut self, path: String, cx: &mut Context<Self>) {
        let volumes = crate::platform::platform().volumes();
        let drive = self
            .places
            .drives
            .iter()
            .find(|drive| drive.path == path && volumes.actions(drive).format)
            .cloned();
        match drive {
            Some(drive) if volumes.actions(&drive).own_format => self.open_format_prompt(drive, cx),
            drive => self.start_format(drive, cx),
        }
    }

    /// Opens the system's format dialog for an unmounted volume of the sidebar.
    pub(crate) fn format_unmounted_volume(&mut self, id: String, cx: &mut Context<Self>) {
        let volumes = crate::platform::platform().volumes();
        let drive = self
            .places
            .unmounted_volumes
            .iter()
            .find(|volume| volume.id == id)
            .map(crate::platform::UnmountedVolume::as_drive)
            .filter(|drive| volumes.actions(drive).format);
        self.start_format(drive, cx);
    }

    /// The system's utility confirms, unmounts and formats; the surveys then see the
    /// volume change.
    fn start_format(&mut self, drive: Option<DriveInfo>, cx: &mut Context<Self>) {
        self.context_menus.clear();
        cx.notify();
        let Some(drive) = drive else {
            return;
        };
        let window = self.current_main_window();
        cx.spawn(async move |this, cx| {
            let owner = window
                .and_then(|window| window.update(cx, |_, window, _| native_owner(window)).ok())
                .flatten();
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().volumes().format(&drive, owner)
            })
            .await;
            let error = match result {
                Ok(Ok(())) | Ok(Err(VolumeError::Cancelled)) => return,
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            let message = if cfg!(target_os = "windows") {
                Message::FormatDiskManagementFailed
            } else {
                Message::FormatDriveFailed
            };
            let _ = this.update(cx, |this, cx| {
                this.toast(ToastKind::Error, message, error, 0, cx);
            });
        })
        .detach();
    }

    /// Opens the Format window over the main window, once that window can host its field.
    fn open_format_prompt(&mut self, drive: DriveInfo, cx: &mut Context<Self>) {
        self.context_menus.clear();
        cx.notify();
        let Some(window) = self.current_main_window() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.show_format_prompt(drive, window, cx));
            });
        })
        .detach();
    }

    fn show_format_prompt(
        &mut self,
        drive: DriveInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.format_prompt.is_some() {
            return;
        }
        self.format_prompt_revision = self.format_prompt_revision.wrapping_add(1);
        let revision = self.format_prompt_revision;
        let handle = cx.entity();
        let (change, cancel, menu) = (handle.clone(), handle.clone(), handle.clone());
        let label = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                String::new(),
                move |text, _, cx| {
                    change.update(cx, |this, cx| {
                        if let Some(prompt) = &mut this.format_prompt {
                            prompt.label_text = text.to_string();
                            cx.notify();
                        }
                    })
                },
                // Enter ends the name: only the Format button formats.
                |_, _| {},
                move |_, cx| cancel.update(cx, |this, cx| this.cancel_format_prompt(cx)),
                move |input, selected, point, window, cx| {
                    menu.update(cx, |this, cx| {
                        this.open_text_context_menu(input, selected, point, window, cx)
                    })
                },
                TextInputOptions {
                    clearable: true,
                    ..Default::default()
                },
                window,
            )
        });
        let usage = Usage::initial(drive.total_bytes);
        let mut prompt = FormatPrompt {
            revision,
            drive: drive.clone(),
            target: None,
            read_error: None,
            partitions: None,
            usage,
            file_system: oxyde_platform_api::commands::volume_format::FileSystem::ExFat,
            cluster: None,
            label,
            label_text: String::new(),
            quick: true,
            verify: false,
            checking: false,
            users: None,
            menu: None,
            bounds: [None; 4],
            focus: cx.focus_handle(),
            controls: std::array::from_fn(|_| cx.focus_handle()),
        };
        prompt.choose_usage(usage);
        self.format_prompt = Some(prompt);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                crate::platform::platform().volumes().format_target(&drive)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let Some(prompt) = this
                    .format_prompt
                    .as_mut()
                    .filter(|prompt| prompt.revision == revision)
                else {
                    return;
                };
                match result {
                    Ok(Ok(target)) => {
                        // The name starts as the volume's own, the usage as Windows would.
                        let name = target.label.clone();
                        let usage = Usage::initial(target.volume_bytes);
                        prompt.target = Some(target);
                        prompt.choose_usage(usage);
                        prompt.label_text = name.clone();
                        let input = prompt.label.clone();
                        input.update(cx, |input, cx| input.set_content(name, cx));
                    }
                    Ok(Err(error)) => prompt.read_error = Some(error.to_string()),
                    Err(error) => prompt.read_error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_format_prompt(&mut self, cx: &mut Context<Self>) {
        self.format_prompt = None;
        cx.notify();
    }

    /// Closes the window of a drive among `gone`: another one may take its letter.
    pub(super) fn close_format_prompt_on(&mut self, gone: &[String], cx: &mut Context<Self>) {
        if self.format_prompt.as_ref().is_some_and(|prompt| {
            gone.iter()
                .any(|root| crate::paths::paths_match(root, &prompt.drive.path))
        }) {
            self.cancel_format_prompt(cx);
        }
    }

    /// Formats as an operation once nothing holds the volume, closing the window; when
    /// programs hold it, the window names them and Format then formats anyway. Copies to
    /// the drive wait for the operation.
    pub(crate) fn submit_format_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self
            .format_prompt
            .as_ref()
            .filter(|prompt| !prompt.checking)
        else {
            return;
        };
        let Some(request) = prompt.request() else {
            return;
        };
        let revision = prompt.revision;
        let roots = erased_roots(prompt, &request.root);
        // Oxyde's own watches would hold the volumes: they follow them again afterwards.
        let watchers: Vec<_> = roots
            .iter()
            .flat_map(|root| self.take_watchers_under(root))
            .collect();
        if request.force {
            self.queue_format(request, watchers, cx);
            return;
        }
        if let Some(prompt) = self.format_prompt.as_mut() {
            prompt.checking = true;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let users = tokio::task::spawn_blocking(move || {
                release_watchers(watchers);
                let volumes = crate::platform::platform().volumes();
                let mut users = VolumeUsers::default();
                for root in roots {
                    let found = volumes.format_users(&root);
                    users.programs.extend(found.programs);
                    users.unidentified |= found.unidentified;
                }
                users.programs.sort();
                users.programs.dedup();
                users
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let Some(prompt) = this
                    .format_prompt
                    .as_mut()
                    .filter(|prompt| prompt.revision == revision)
                else {
                    return;
                };
                prompt.checking = false;
                if prompt.request().as_ref() != Some(&request) {
                    // Changed meanwhile: neither the format nor the consent asked for.
                    cx.notify();
                } else if users.busy() {
                    prompt.users = Some(users);
                    cx.notify();
                } else {
                    this.queue_format(request, Vec::new(), cx);
                }
            });
        })
        .detach();
    }

    fn queue_format(
        &mut self,
        request: oxyde_platform_api::commands::volume_format::FormatRequest,
        watchers: Vec<(String, super::drive_watchers::DirectoryWatcher)>,
        cx: &mut Context<Self>,
    ) {
        self.format_prompt = None;
        cx.notify();
        let root = request.root.clone();
        let operations = self.file_ops.clone();
        let window = self.current_main_window();
        // As `queue_archive_operation`: the runtime is reached from a spawned task.
        cx.spawn(async move |this, cx| {
            use oxyde_fs::systems::file_ops::OpStatus;
            let mut request = request;
            // A disk reset's elevation prompt sits over the main window.
            request.owner = window
                .and_then(|window| window.update(cx, |_, window, _| native_owner(window)).ok())
                .flatten();
            let operation = oxyde_fs::systems::file_ops::FileOperation::format_volume(request);
            let _ = tokio::task::spawn_blocking(move || release_watchers(watchers)).await;
            let runtime = tokio::runtime::Handle::current();
            let Ok(id) = this.update(cx, |this, cx| {
                let id =
                    this.file_ops
                        .queue_operation_on(&runtime, this.history.clone(), operation);
                this.watch_file_operation(id.clone(), cx);
                id
            }) else {
                return;
            };
            while operations.operation_progress(&id).is_some_and(|progress| {
                !matches!(
                    progress.status,
                    OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
                )
            }) {
                let tick = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(500));
                futures::future::select(Box::pin(tick), Box::pin(operations.next_change())).await;
            }
            let _ = this.update(cx, |this, cx| this.format_ended(&root, cx));
        })
        .detach();
    }

    /// Takes out the watches of folders on the volume at `root`, for `release_watchers`.
    fn take_watchers_under(
        &mut self,
        root: &str,
    ) -> Vec<(String, super::drive_watchers::DirectoryWatcher)> {
        let paths: Vec<String> = self
            ._path_watchers
            .keys()
            .filter(|path| on_volume(path, root))
            .cloned()
            .collect();
        paths
            .into_iter()
            .filter_map(|path| {
                let watcher = self.take_watcher(&path)?;
                Some((path, watcher))
            })
            .collect()
    }

    /// A format dismounts its volume, which ends the watches made meanwhile: they are
    /// made again on the new file system.
    pub(crate) fn format_ended(&mut self, root: &str, cx: &mut Context<Self>) {
        let watchers = self.take_watchers_under(root);
        cx.spawn(async move |this, cx| {
            let _ = tokio::task::spawn_blocking(move || release_watchers(watchers)).await;
            let _ = this.update(cx, |this, cx| {
                this.reconcile_watchers(cx);
                this.refresh_all_tabs(cx);
            });
        })
        .detach();
    }
}

/// The roots of the volumes a format erases: the drive's, and with a disk reset the
/// disk's other lettered volumes.
fn erased_roots(prompt: &FormatPrompt, root: &str) -> Vec<String> {
    let mut roots = vec![root.to_string()];
    if prompt.partitions.is_some() {
        if let Some(target) = &prompt.target {
            roots.extend(
                target
                    .other_volumes
                    .iter()
                    .map(|volume| format!("{volume}\\")),
            );
        }
    }
    roots
}

/// Releases watches and waits for their handles to close, as `release_drive` does.
fn release_watchers(watchers: Vec<(String, super::drive_watchers::DirectoryWatcher)>) {
    for (path, watcher) in watchers {
        if let Err(error) = watcher.release(&path) {
            log::debug!("Releasing watcher on {path} before formatting: {error}");
        }
    }
}

/// `path` lies on the volume whose root is `root` (`F:\`).
fn on_volume(path: &str, root: &str) -> bool {
    path.len() >= root.len()
        && path.is_char_boundary(root.len())
        && path[..root.len()].eq_ignore_ascii_case(root)
}

/// The window the system's dialog sits over, where the system parents it (Windows).
pub(crate) fn native_owner(window: &Window) -> Option<u64> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as u64),
        _ => None,
    }
}
