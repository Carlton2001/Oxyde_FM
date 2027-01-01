//! Remote locations that ask for credentials. Opened by URI, such as `smb://server/share` on
//! Linux, a share is mounted with the credentials its server asks for, as Nautilus does, then
//! browsed at its local path; servers and the network list stay listed by URI. On Windows a
//! `\\server\share` path that refused to be listed signs in with the system's dialog, as
//! Explorer does, then is listed again.
use super::*;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::platform::{PasswordSave, RemoteAnswer, RemoteError, RemoteLocation, RemotePrompt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

pub(crate) struct RemoteLogin {
    pub prompt: RemotePrompt,
    /// User, domain and password.
    pub inputs: Vec<Entity<TextInput>>,
    /// Kept as typed: an input calling back cannot be read while it updates.
    pub values: [String; 3],
    /// The password field's eye shows its characters.
    pub revealed: bool,
    pub anonymous: bool,
    pub save: PasswordSave,
    pub focus: FocusHandle,
    /// The first field to type in.
    pub initial: FocusHandle,
    /// Anonymous, password saving, cancel and connect.
    pub controls: Vec<FocusHandle>,
    reply: Option<oneshot::Sender<RemoteAnswer>>,
    /// The connection asking: leaving its address closes the prompt.
    connection: Arc<AtomicBool>,
    /// The window the prompt opens over: the one whose tab connects, a file chooser's
    /// included.
    pub(super) over: Option<AnyWindowHandle>,
}

/// A connection a tab waits for.
pub(crate) struct Connection {
    pub(crate) request: u64,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) uri: String,
}

enum Progress {
    Prompt(RemotePrompt, oneshot::Sender<RemoteAnswer>),
    Done(Result<RemoteLocation, RemoteError>),
}

impl OxydeApp {
    /// Connects before listing; a share then opens at its local path.
    pub(super) fn connect_remote_tab(
        &mut self,
        tab_id: String,
        request_id: u64,
        uri: String,
        cx: &mut Context<Self>,
    ) {
        self.run_connection(tab_id, request_id, uri, cx, Self::finish_remote_connection);
    }

    /// Signs in to the server that refused to list `path`, where the system says it may
    /// help; true when the refusal is not to be shown. A background tab stays unlisted and
    /// asks once shown; a list already shown is refreshed without asking.
    pub(super) fn sign_in_after_refusal(
        &mut self,
        tab_id: &str,
        path: &str,
        failure: &oxyde_core::models::CommandError,
        denied: bool,
        waited: std::time::Duration,
        cx: &mut Context<Self>,
    ) -> bool {
        let code = crate::errors::system_code(failure);
        if !crate::platform::platform().sign_in_may_help(path, code, waited) {
            return false;
        }
        let Some(tab) = self.tab_mut(tab_id).filter(|tab| tab.path == path) else {
            return false;
        };
        if matches!(tab.load_status, crate::workspace::TabLoadStatus::Ready) {
            return false;
        }
        tab.clear_files();
        tab.load_status = crate::workspace::TabLoadStatus::Loading;
        let mut shown = false;
        self.state
            .layout
            .visit_panes(&mut |pane| shown |= pane.active_tab().id == tab_id);
        cx.notify();
        if !shown {
            return true;
        }
        let refused = crate::errors::path_load_status(failure).at(path);
        let failure = format!("{failure:?}");
        self.next_file_request = self.next_file_request.wrapping_add(1);
        let request_id = self.next_file_request;
        self.pending_file_requests
            .insert(tab_id.to_string(), request_id);
        self.run_connection(
            tab_id.to_string(),
            request_id,
            path.to_string(),
            cx,
            move |this, tab_id, path, result, cx| match result {
                Ok(_) => this.list_signed_in_tab(tab_id, path, cx),
                // Nothing a password changes: the listing's own refusal.
                Err(RemoteError::NotNeeded | RemoteError::Unsupported) => {
                    log::warn!("Cannot list {path}: {failure}");
                    if let Some(tab) = this.tab_mut(tab_id).filter(|tab| tab.path == path) {
                        tab.load_status = refused;
                        tab.denied_folder = denied.then(|| path.to_string());
                        tab.administrator_reach = false;
                        cx.notify();
                    }
                }
                Err(error) => this.finish_remote_connection(tab_id, path, Err(error), cx),
            },
        );
        true
    }

    fn list_signed_in_tab(&mut self, tab_id: &str, path: &str, cx: &mut Context<Self>) {
        // The watchers refused with the session are tried again at once.
        self.failed_watchers.clear();
        self.enter_window_of_tab(tab_id);
        let mut target = None;
        self.state.layout.visit_panes(&mut |pane| {
            if let Some(index) = pane
                .tabs
                .iter()
                .position(|tab| tab.id == tab_id && tab.path == path)
            {
                target = Some((pane.id.clone(), index));
            }
        });
        if let Some((pane_id, index)) = target {
            self.list_tab(&pane_id, index, path.to_string(), true, false, cx);
        }
    }

    /// A tab or its window closed: its connection in progress gives up, its prompt with it.
    pub(super) fn cancel_closed_connections(&mut self) {
        let closed: Vec<String> = self
            .remote_connections
            .keys()
            .filter(|id| {
                !self.workspaces().any(|workspace| {
                    let mut open = false;
                    workspace.layout.visit_panes(&mut |pane| {
                        open |= pane.tabs.iter().any(|tab| tab.id == **id)
                    });
                    open
                })
            })
            .cloned()
            .collect();
        for tab_id in closed {
            self.cancel_remote_connection(&tab_id);
        }
    }

    /// Connects in the background for the tab's request `request_id`; `finish` takes the
    /// outcome unless the tab asked for something else meanwhile.
    fn run_connection(
        &mut self,
        tab_id: String,
        request_id: u64,
        uri: String,
        cx: &mut Context<Self>,
        finish: impl FnOnce(&mut Self, &str, &str, Result<RemoteLocation, RemoteError>, &mut Context<Self>)
            + 'static,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.remote_connections.insert(
            tab_id.clone(),
            Connection {
                request: request_id,
                cancel: cancel.clone(),
                uri: uri.clone(),
            },
        );
        let over = self.current_main_window();
        cx.spawn(async move |_, cx| {
            let result = connect(&handle, cx, uri.clone(), cancel, over).await;
            handle.update(cx, |this, cx| {
                if this
                    .remote_connections
                    .get(&tab_id)
                    .is_some_and(|connection| connection.request == request_id)
                {
                    this.remote_connections.remove(&tab_id);
                }
                // Told even to a tab that left: the password was not kept.
                let result = match result {
                    Ok(RemoteLocation::Unremembered { path, reason }) => {
                        let message = Message::RemotePasswordNotSaved;
                        this.toast(ToastKind::Warning, message, reason, 0, cx);
                        Ok(RemoteLocation::Local(path))
                    }
                    result => result,
                };
                if this.pending_file_requests.get(&tab_id) != Some(&request_id) {
                    return;
                }
                this.pending_file_requests.remove(&tab_id);
                finish(this, &tab_id, &uri, result, cx);
            });
        })
        .detach();
    }

    fn finish_remote_connection(
        &mut self,
        tab_id: &str,
        uri: &str,
        result: Result<RemoteLocation, RemoteError>,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_tab(tab_id);
        let mut target = None;
        self.state.layout.visit_panes_mut(&mut |pane| {
            if let Some(index) = pane
                .tabs
                .iter()
                .position(|tab| tab.id == tab_id && tab.path == uri)
            {
                target = Some((pane.id.clone(), index));
            }
        });
        let Some((pane_id, index)) = target else {
            return;
        };
        let path = match result {
            Ok(RemoteLocation::Local(path) | RemoteLocation::Unremembered { path, .. }) => {
                path.to_string_lossy().into_owned()
            }
            Ok(RemoteLocation::Browse(_)) => {
                self.browsable_remotes.insert(uri.to_string());
                uri.to_string()
            }
            // Dismissed: back where the user came from, as Nautilus stays there.
            Err(RemoteError::Cancelled) => self
                .tab_mut(tab_id)
                .and_then(|tab| tab.back_stack.pop())
                .unwrap_or_else(crate::workspace::WorkspaceState::home_location),
            Err(error) => {
                log::warn!("Cannot connect to {uri}: {error}");
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.load_status =
                        crate::workspace::TabLoadStatus::Error(Message::RemoteConnectFailed);
                }
                let (message, detail) = match error {
                    RemoteError::CredentialConflict(server) => {
                        (Message::RemoteCredentialConflict, server)
                    }
                    error => (Message::RemoteConnectFailedToast, error.to_string()),
                };
                self.toast(ToastKind::Error, message, detail, 0, cx);
                cx.notify();
                return;
            }
        };
        let drives = self.places.drives.clone();
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        super::sizes::follow_sizes(tab, &path, &drives);
        tab.path = path.clone();
        self.request_tab_files(&pane_id, index, path, true, cx);
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    /// Drops a recent server, then lists the network again without it.
    pub(crate) fn forget_recent_server(&mut self, uri: String, cx: &mut Context<Self>) {
        self.context_menus.clear();
        cx.spawn(async move |this, cx| {
            let _ = tokio::task::spawn_blocking(move || {
                crate::platform::platform().forget_recent_server(&uri)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.for_each_main_window(cx, |this, cx| {
                    let mut tabs = Vec::new();
                    this.state.layout.visit_panes(&mut |pane| {
                        for (index, tab) in pane.tabs.iter().enumerate() {
                            if tab.path == "__network_vincinity__" {
                                tabs.push((pane.id.clone(), index));
                            }
                        }
                    });
                    for (pane_id, index) in tabs {
                        this.refresh_tab_files(&pane_id, index, "__network_vincinity__".into(), cx);
                    }
                });
            });
        })
        .detach();
    }

    /// The tab went elsewhere: its connection in progress gives up.
    pub(super) fn cancel_remote_connection(&mut self, tab_id: &str) {
        if let Some(Connection { cancel, .. }) = self.remote_connections.remove(tab_id) {
            self.abandon_connection(&cancel);
        }
    }

    /// A connection no longer wanted gives up, its credentials prompt with it.
    pub(super) fn abandon_connection(&mut self, cancel: &Arc<AtomicBool>) {
        cancel.store(true, Ordering::Release);
        // Its credentials prompt would otherwise stay up and block the worker.
        if self
            .remote_login
            .as_ref()
            .is_some_and(|login| Arc::ptr_eq(&login.connection, cancel))
        {
            self.dismiss_remote_login();
        }
    }

    fn show_remote_login(
        &mut self,
        prompt: RemotePrompt,
        reply: oneshot::Sender<RemoteAnswer>,
        connection: Arc<AtomicBool>,
        over: Option<AnyWindowHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if connection.load(Ordering::Acquire) {
            let _ = reply.send(RemoteAnswer::Cancel);
            return;
        }
        // One prompt at a time; a second connection asking meanwhile gives up.
        if self.remote_login.is_some() {
            let _ = reply.send(RemoteAnswer::Cancel);
            return;
        }
        if !prompt.choices.is_empty() {
            let controls: Vec<_> = prompt.choices.iter().map(|_| cx.focus_handle()).collect();
            // The last choice is GVfs's refusal: the safe default.
            let initial = controls
                .last()
                .cloned()
                .unwrap_or_else(|| cx.focus_handle());
            self.remote_login = Some(RemoteLogin {
                prompt,
                initial,
                inputs: Vec::new(),
                values: Default::default(),
                revealed: false,
                anonymous: false,
                save: PasswordSave::Never,
                focus: cx.focus_handle(),
                controls,
                reply: Some(reply),
                connection: connection.clone(),
                over,
            });
            cx.notify();
            return;
        }
        let handle = cx.entity();
        let values = [prompt.user.clone(), prompt.domain.clone(), String::new()];
        let inputs: Vec<_> = values
            .iter()
            .cloned()
            .enumerate()
            .map(|(index, value)| {
                let change = handle.clone();
                let submit = handle.clone();
                let cancel = handle.clone();
                let menu = handle.clone();
                cx.new(|cx| {
                    let input = TextInput::new(
                        cx,
                        "",
                        value,
                        move |text, _, cx| {
                            change.update(cx, |this, _| {
                                if let Some(login) = &mut this.remote_login {
                                    login.values[index] = text.to_string();
                                }
                            })
                        },
                        move |window, cx| {
                            submit
                                .update(cx, |this, cx| this.answer_remote_login(false, window, cx))
                        },
                        move |window, cx| {
                            cancel.update(cx, |this, cx| this.answer_remote_login(true, window, cx))
                        },
                        move |input, selected, point, window, cx| {
                            menu.update(cx, |this, cx| {
                                this.open_text_context_menu(input, selected, point, window, cx)
                            })
                        },
                        // The password sits in `password_field`'s frame, by its eye.
                        if index < 2 {
                            TextInputOptions {
                                clearable: true,
                                ..Default::default()
                            }
                        } else {
                            TextInputOptions {
                                appearance: InputAppearance::Embedded,
                                ..Default::default()
                            }
                        },
                        window,
                    );
                    if index == 2 {
                        input.password()
                    } else {
                        input
                    }
                })
            })
            .collect();
        // The password is what a known user still has to type.
        let first = if prompt.needs_user && prompt.user.is_empty() {
            0
        } else {
            2
        };
        let initial = inputs[first].read(cx).focus_handle.clone();
        self.remote_login = Some(RemoteLogin {
            prompt,
            initial,
            inputs,
            values,
            revealed: false,
            anonymous: false,
            save: PasswordSave::Never,
            focus: cx.focus_handle(),
            controls: (0..4).map(|_| cx.focus_handle()).collect(),
            reply: Some(reply),
            connection: connection.clone(),
            over,
        });
        cx.notify();
    }

    pub(crate) fn answer_remote_login(
        &mut self,
        cancel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut login) = self.remote_login.take() else {
            return;
        };
        let answer = if cancel {
            RemoteAnswer::Cancel
        } else if login.anonymous {
            RemoteAnswer::Anonymous
        } else {
            let [user, domain, password] = std::mem::take(&mut login.values);
            RemoteAnswer::Login {
                user: user.trim().to_string(),
                domain: domain.trim().to_string(),
                password,
                save: if login.prompt.saving {
                    login.save
                } else {
                    PasswordSave::Never
                },
            }
        };
        if let Some(reply) = login.reply.take() {
            let _ = reply.send(answer);
        }
        self.context_menus.clear();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Answers a server's question with the choice at `index`.
    pub(crate) fn answer_remote_question(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut login) = self.remote_login.take() else {
            return;
        };
        if let Some(reply) = login.reply.take() {
            let _ = reply.send(RemoteAnswer::Choice(index));
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// The dialog could not open: the connection gives up.
    pub(super) fn dismiss_remote_login(&mut self) {
        if let Some(reply) = self
            .remote_login
            .take()
            .and_then(|mut login| login.reply.take())
        {
            let _ = reply.send(RemoteAnswer::Cancel);
        }
    }

    pub(crate) fn toggle_remote_anonymous(&mut self, cx: &mut Context<Self>) {
        let Some(login) = self
            .remote_login
            .as_mut()
            .filter(|login| login.prompt.anonymous)
        else {
            return;
        };
        login.anonymous = !login.anonymous;
        cx.notify();
    }

    pub(crate) fn toggle_remote_password_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(login) = &mut self.remote_login else {
            return;
        };
        let Some(input) = login.inputs.get(2) else {
            return;
        };
        login.revealed = !login.revealed;
        let masked = !login.revealed;
        input.update(cx, |input, cx| input.set_masked(masked, cx));
        cx.notify();
    }

    pub(crate) fn set_remote_password_save(&mut self, save: PasswordSave, cx: &mut Context<Self>) {
        let Some(login) = &mut self.remote_login else {
            return;
        };
        login.save = save;
        cx.notify();
    }
}

/// Mounts on a blocking worker; each prompt waits for the dialog's answer, which opens
/// over `over`, else over the main window.
pub(super) async fn connect(
    handle: &Entity<OxydeApp>,
    cx: &mut AsyncApp,
    uri: String,
    cancel: Arc<AtomicBool>,
    over: Option<AnyWindowHandle>,
) -> Result<RemoteLocation, RemoteError> {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let target = uri.clone();
    let worker_cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let result = crate::platform::platform().connect_remote(
            &target,
            &mut |prompt| {
                let (reply, answer) = oneshot::channel();
                if sender
                    .send(Progress::Prompt(prompt.clone(), reply))
                    .is_err()
                {
                    return RemoteAnswer::Cancel;
                }
                answer.blocking_recv().unwrap_or(RemoteAnswer::Cancel)
            },
            &worker_cancel,
        );
        let _ = sender.send(Progress::Done(result));
    });
    while let Some(progress) = receiver.recv().await {
        match progress {
            Progress::Prompt(prompt, reply) if prompt.system_dialog.is_some() => {
                if cancel.load(Ordering::Acquire) {
                    let _ = reply.send(RemoteAnswer::Cancel);
                    continue;
                }
                let window =
                    over.or_else(|| handle.update(cx, |this, _| this.current_main_window()));
                ask_with_system_dialog(cx, prompt, reply, window);
            }
            Progress::Prompt(prompt, reply) => {
                // A dropped reply answers Cancel.
                let Some(window) =
                    over.or_else(|| handle.update(cx, |this, _| this.current_main_window()))
                else {
                    continue;
                };
                let handle = handle.clone();
                let cancel = cancel.clone();
                let _ = window.update(cx, |_, window, cx| {
                    handle.update(cx, |this, cx| {
                        this.show_remote_login(prompt, reply, cancel, over, window, cx)
                    });
                });
            }
            Progress::Done(result) => return result,
        }
    }
    Err(RemoteError::Other(format!("The connection to {uri} ended")))
}

/// The title and message of the system's dialog for `server`. The system draws them: without
/// the isolation marks around the name, which it may show.
fn system_dialog_texts(i18n: &crate::i18n::I18n, server: &str) -> (String, String) {
    let mut args = fluent_bundle::FluentArgs::new();
    args.set("detail", server);
    let message = i18n.text_with_args(Message::RemoteSystemLoginMessage, &args);
    (
        i18n.text(Message::RemoteSystemLoginTitle).to_string(),
        message.replace(['\u{2068}', '\u{2069}'], ""),
    )
}

/// The system's own credential dialog, over `window`, on a thread of its own: it holds it
/// until answered.
fn ask_with_system_dialog(
    cx: &mut AsyncApp,
    prompt: RemotePrompt,
    reply: oneshot::Sender<RemoteAnswer>,
    window: Option<AnyWindowHandle>,
) {
    let (title, message) = cx.update(|cx| system_dialog_texts(cx.i18n(), &prompt.message));
    let owner = window.and_then(|window| {
        window
            .update(cx, |_, window, _| {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as u64),
                    _ => None,
                }
            })
            .ok()
            .flatten()
    });
    // A thread that cannot start drops the reply, which answers Cancel.
    let started = std::thread::Builder::new()
        .name("credential-dialog".into())
        .spawn(move || {
            let answer = crate::platform::platform()
                .ask_with_system_dialog(&prompt, &title, &message, owner);
            let _ = reply.send(answer);
        });
    if let Err(error) = started {
        log::warn!("Cannot show the credential dialog: {error}");
    }
}

#[cfg(test)]
#[path = "remote/tests/sign_in.rs"]
mod tests;
