//! Rename, New folder, New file, their Undo and Redo, and the Undo of a copy or a move where
//! the user's rights do not reach, and what the Recycle Bin gives back there: once refused, Oxyde asks whether to continue as
//! administrator, in the window the action comes from, then the system asks in its own way.
use super::new_item::NewItem;
use super::new_link::{LinkRequest, Linked};
use super::*;
use crate::i18n::Language;
use crate::platform::{Administrator, AdministratorError};
use oxyde_core::models::CommandError;
use oxyde_fs::commands::administered::{self, AdministeredEntry, ClosedItem, Place, Replay};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The action that was refused, done again as it was asked.
#[derive(Clone)]
pub(crate) enum AdministeredWork {
    Rename {
        old: String,
        new: String,
        place: Place,
        generation: u64,
    },
    Create {
        tab_id: String,
        folder: String,
        place: Place,
        item: NewItem,
    },
    Replay {
        entry: AdministeredEntry,
        replay: Replay,
    },
    /// Out of the Recycle Bin; never empty.
    Restore { items: Vec<ClosedItem> },
    /// Links or shortcuts the folder refused; never empty.
    Link { requests: Vec<LinkRequest> },
}

pub(crate) struct AdministratorPrompt {
    pub(super) id: u64,
    pub(crate) work: AdministeredWork,
    /// The main window the action comes from.
    pub(super) window: Option<WindowId>,
    pub(crate) cancel: FocusHandle,
    pub(crate) confirm: FocusHandle,
}

/// Where the rename of a window stands with an administrator.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RenameConsent {
    #[default]
    NotAsked,
    /// Its dialog gives way to the question, then to the system's.
    Asked,
    /// The name stays, to change or to submit again.
    Declined,
}

enum Done {
    Renamed,
    Created(super::new_item::Created),
    Replayed(administered::Replayed),
    /// How many are back, then what stays in the bin and why.
    Restored(usize, Vec<(PathBuf, AdministratorError)>),
    Linked(Linked),
}

impl AdministeredWork {
    /// The item whose folder changes.
    pub(crate) fn item(&self) -> PathBuf {
        match self {
            Self::Rename { old, .. } => oxyde_core::utils::path_text::decode(old),
            Self::Create { folder, .. } => PathBuf::from(folder),
            Self::Replay { entry, .. } => entry.item.clone(),
            Self::Restore { items } => items
                .first()
                .map(ClosedItem::original_path)
                .unwrap_or_default(),
            Self::Link { requests } => requests
                .first()
                .map(|request| request.folder.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn count(&self) -> usize {
        match self {
            Self::Restore { items } => items.len(),
            _ => 1,
        }
    }

    /// The folder to show: None where the items have several.
    pub(crate) fn place(&self) -> Option<PathBuf> {
        let folder = self.folder();
        let elsewhere = match self {
            Self::Restore { items } => items
                .iter()
                .any(|item| item.original_path().parent() != Some(&*folder)),
            Self::Link { requests } => requests.iter().any(|request| request.folder != folder),
            _ => false,
        };
        (!elsewhere).then_some(folder)
    }

    pub(crate) fn folder(&self) -> PathBuf {
        let item = self.item();
        match self {
            Self::Create { .. } | Self::Link { .. } => item,
            _ => item.parent().map(Path::to_path_buf).unwrap_or(item),
        }
    }

    /// Off the UI thread.
    fn perform(
        &self,
        side: &dyn Administrator,
        history: &oxyde_fs::models::HistoryManager,
        language: Language,
    ) -> Result<Done, AdministratorError> {
        match self {
            Self::Rename {
                old, new, place, ..
            } => {
                let _held = place.held()?;
                // The names the refused attempt had checked, read the same way.
                let path = |text: &str| {
                    oxyde_core::utils::path_security::validate_path(text)
                        .map(|path| oxyde_core::utils::path_text::decode(&path.to_string_lossy()))
                        .map_err(|error| std::io::Error::other(error.to_string()))
                };
                let proof = administered::rename(side, &path(old)?, &path(new)?, None)?;
                if let Some(proof) = proof {
                    oxyde_archive::commands::io::record_captured_rename(history, old, new, proof);
                }
                Ok(Done::Renamed)
            }
            Self::Create {
                folder,
                place,
                item,
                ..
            } => {
                let _held = place.held()?;
                item.create_as_administrator(Path::new(folder), language, side)
                    .map(Done::Created)
            }
            Self::Replay { entry, replay } => {
                entry.check_places()?;
                administered::replay(history, &entry.id, *replay, side).map(Done::Replayed)
            }
            Self::Restore { items } => put_back(items, &ClosedItem::original_path, &|item| {
                item.put_back(side)
            }),
            Self::Link { requests } => {
                super::new_link::make(requests, language, Some(side)).map(Done::Linked)
            }
        }
    }
}

/// Restores each of `items`, whose place `path` gives. Without the administrator from some
/// point on, tells what is back all the same.
fn put_back<T>(
    items: &[T],
    path: &dyn Fn(&T) -> PathBuf,
    restore: &dyn Fn(&T) -> Result<(), AdministratorError>,
) -> Result<Done, AdministratorError> {
    let mut restored = 0;
    let mut failures = Vec::new();
    let kept = |item: &T, error: AdministratorError| {
        let path = path(item);
        log::warn!("Not restored as administrator: {}: {error}", path.display());
        (path, error)
    };
    for (index, item) in items.iter().enumerate() {
        match restore(item) {
            Ok(()) => restored += 1,
            // Another item may have better luck.
            Err(error @ (AdministratorError::Failed(_) | AdministratorError::Refused(_))) => {
                failures.push(kept(item, error))
            }
            Err(error) if restored == 0 => return Err(kept(item, error).1),
            Err(error) => {
                // First: it is why all the next ones stay.
                failures.insert(0, kept(item, error));
                let left = items[index + 1..].iter();
                failures.extend(
                    left.map(|item| kept(item, AdministratorError::Lost("not reached".into()))),
                );
                break;
            }
        }
    }
    Ok(Done::Restored(restored, failures))
}

/// How long an administrator who created an item waits for its first name.
const NAMING: Duration = Duration::from_secs(2 * 60);

/// The administrator who just created the item `path`: its first name is part of the same
/// agreement. Kept by the window the name is typed in, and let go after a while.
pub(crate) struct NamingAgreement {
    path: String,
    place: Place,
    side: Arc<Mutex<Option<Arc<dyn Administrator>>>>,
    until: Instant,
    _expiry: Task<()>,
}

impl NamingAgreement {
    fn new(
        path: String,
        place: Place,
        side: Arc<dyn Administrator>,
        wait: Duration,
        cx: &App,
    ) -> Self {
        let side = Arc::new(Mutex::new(Some(side)));
        let expiry = cx.background_executor().timer(wait);
        let expired = side.clone();
        Self {
            path,
            place,
            side,
            until: Instant::now() + wait,
            _expiry: cx.background_spawn(async move {
                expiry.await;
                drop(taken(&expired));
            }),
        }
    }

    fn take(self) -> Option<Arc<dyn Administrator>> {
        // The timer may be late, after the computer slept.
        taken(&self.side).filter(|_| Instant::now() < self.until)
    }
}

impl Drop for NamingAgreement {
    fn drop(&mut self) {
        // The task cancelled lets go of it later.
        taken(&self.side);
    }
}

fn taken(side: &Mutex<Option<Arc<dyn Administrator>>>) -> Option<Arc<dyn Administrator>> {
    side.lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
}

/// None for the failures the action has its own words for.
fn failure_message(error: &AdministratorError) -> Option<Message> {
    match error {
        AdministratorError::Unavailable(_) => Some(Message::AdministratorUnavailable),
        AdministratorError::Refused(_) => Some(Message::AdministratorRefused),
        AdministratorError::Lost(_) => Some(Message::AdministratorLost),
        // Its words name the item.
        AdministratorError::Unnamed(_) => None,
        AdministratorError::Declined | AdministratorError::Failed(_) => None,
    }
}

impl OxydeApp {
    /// A file chooser belongs to another application: it asks for no administrator.
    pub(crate) fn offers_administrator(&self) -> bool {
        self.chooser.is_none()
    }

    /// Asks whether to continue `work`, which the user's rights refused. The first name of
    /// an item an administrator just created belongs to its creation: nothing is asked again.
    pub(super) fn ask_administrator(
        &mut self,
        work: AdministeredWork,
        window: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        match &work {
            AdministeredWork::Rename { old, place, .. } => {
                self.rename_consent = RenameConsent::Asked;
                let agreed = self
                    .created_as_administrator
                    .take_if(|agreement| {
                        agreement.path == *old && agreement.place.is_that_of(place)
                    })
                    .and_then(NamingAgreement::take);
                if let Some(side) = agreed {
                    self.run_as_administrator(work, window, Some(side), cx);
                    return;
                }
            }
            // The entry stays the last one until it is answered.
            AdministeredWork::Replay { .. } => self.history_operation_in_progress = true,
            AdministeredWork::Restore { .. } => self.trash_busy = true,
            AdministeredWork::Create { .. } | AdministeredWork::Link { .. } => {}
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.administrator_prompts.push_back(AdministratorPrompt {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            work,
            window,
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
        });
        cx.notify();
    }

    /// Answers the question shown. Declined, nothing was done, and a name being typed stays.
    pub(crate) fn answer_administrator(&mut self, agreed: bool, cx: &mut Context<Self>) {
        let Some(prompt) = self.administrator_prompts.pop_front() else {
            return;
        };
        if let Some(window) = prompt.window {
            self.enter_window(window);
        }
        if agreed {
            self.run_as_administrator(prompt.work, prompt.window, None, cx);
        } else {
            self.leave_administered(&prompt.work);
        }
        cx.notify();
    }

    /// Nothing was done: a name being typed stays, and its field takes the keyboard again.
    fn leave_administered(&mut self, work: &AdministeredWork) {
        match work {
            AdministeredWork::Rename {
                old, generation, ..
            } => {
                if self.editing_path.as_ref() == Some(old) {
                    self.rename_consent = RenameConsent::Declined;
                }
                if *generation == self.rename_generation {
                    self.rename_pending = false;
                }
            }
            AdministeredWork::Replay { .. } => self.history_operation_in_progress = false,
            AdministeredWork::Restore { .. } => self.trash_busy = false,
            AdministeredWork::Create { .. } | AdministeredWork::Link { .. } => {}
        }
    }

    /// A click elsewhere submits the name typed in place, except once the administrator was
    /// declined for it: it would only ask again.
    pub(super) fn leaves_declined_rename(&self, window: &Window) -> bool {
        self.inline_rename
            && self.rename_consent == RenameConsent::Declined
            && !window.last_input_was_keyboard()
    }

    fn still_named(&self, work: &AdministeredWork) -> bool {
        matches!(work, AdministeredWork::Rename { old, generation, .. }
            if self.rename_generation == *generation
                && self.editing_path.as_ref() == Some(old))
    }

    fn run_as_administrator(
        &mut self,
        work: AdministeredWork,
        window: Option<WindowId>,
        side: Option<Arc<dyn Administrator>>,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let cancel = match work {
            AdministeredWork::Rename { .. } => self.rename_cancel.clone(),
            _ => Default::default(),
        };
        let history = self.history.clone();
        let language = cx.i18n().language();
        let main = self.report_window(window);
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let owner = main
                    .and_then(|main| {
                        main.update(&mut cx, |_, window, _| drive_format::native_owner(window))
                            .ok()
                    })
                    .flatten();
                let result = tokio::task::spawn_blocking({
                    let work = work.clone();
                    move || {
                        let side = match side {
                            Some(side) => side,
                            None => crate::platform::platform().administrator(
                                &work.folder(),
                                owner,
                                &cancel,
                            )?,
                        };
                        // Given up while the system was asking.
                        if cancel.load(std::sync::atomic::Ordering::Acquire) {
                            return Err(AdministratorError::Declined);
                        }
                        let done = work.perform(&*side, &history, language)?;
                        Ok((done, side))
                    }
                })
                .await
                .unwrap_or_else(|error| Err(std::io::Error::other(error).into()));
                handle.update(&mut cx, |this, cx| {
                    if let Some(window) = window {
                        this.enter_window(window);
                    }
                    this.reporting_from(window, |this| match result {
                        Ok((done, side)) => this.finish_administered(work, done, side, cx),
                        Err(error) => this.report_administered(work, error, cx),
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn finish_administered(
        &mut self,
        work: AdministeredWork,
        done: Done,
        side: Arc<dyn Administrator>,
        cx: &mut Context<Self>,
    ) {
        match (&work, done) {
            (AdministeredWork::Rename { old, new, .. }, _) => {
                self.follow_rename(old, new, cx);
                let current = self.still_named(&work);
                self.leave_administered(&work);
                self.rename_consent = RenameConsent::NotAsked;
                if current {
                    self.end_rename(cx);
                } else {
                    self.refresh_all_tabs(cx);
                }
            }
            (
                AdministeredWork::Create {
                    tab_id,
                    folder,
                    place,
                    item,
                },
                Done::Created(created),
            ) => {
                let path = self.show_created_item(
                    tab_id.clone(),
                    folder.clone(),
                    item.is_dir(),
                    created,
                    cx,
                );
                // Kept only for the name about to be typed.
                self.created_as_administrator = self
                    .created_item_rename
                    .as_ref()
                    .is_some_and(|(_, named, _)| *named == path)
                    .then(|| NamingAgreement::new(path, place.clone(), side, NAMING, cx));
            }
            (AdministeredWork::Replay { replay, .. }, done) => {
                self.history_operation_in_progress = false;
                let message = match replay {
                    Replay::Undo => Message::ToastUndo,
                    Replay::Redo => Message::ToastRedo,
                };
                let left = match done {
                    Done::Replayed(left) => left,
                    _ => administered::Replayed::default(),
                };
                if !left.rights_left.is_empty() {
                    self.tell_rights_left(&left.rights_left, cx);
                }
                if !left.links_left.is_empty() {
                    self.tell_links_left(&left.links_left, cx);
                }
                if left.rights_left.is_empty() && left.links_left.is_empty() {
                    self.toast(ToastKind::Success, message, String::new(), 0, cx);
                }
                self.refresh_all_tabs(cx);
            }
            (AdministeredWork::Restore { .. }, Done::Restored(restored, failures)) => {
                self.leave_administered(&work);
                if let Some((path, error)) = failures.first() {
                    let reason = match failure_message(error) {
                        Some(message) => cx.i18n().text(message).to_string(),
                        None => crate::format::error_detail(&error.to_string(), cx.i18n()),
                    };
                    let path = path.to_string_lossy();
                    // Any other reason stopped it there: some items were not processed.
                    let summary = match error {
                        AdministratorError::Failed(_) | AdministratorError::Refused(_) => {
                            trash_settings::restore_summary
                        }
                        _ => trash_settings::restore_stopped_summary,
                    };
                    let first = format!("{path}\n{reason}");
                    let detail = summary(restored, failures.len(), &first, cx);
                    self.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
                } else {
                    self.toast(
                        ToastKind::Success,
                        Message::ToastRestored,
                        String::new(),
                        restored,
                        cx,
                    );
                }
                self.refresh_all_tabs(cx);
            }
            (AdministeredWork::Link { requests }, Done::Linked(linked)) => {
                let selection = self.track_links(requests);
                self.finish_links(linked, selection, cx);
            }
            (
                AdministeredWork::Create { .. }
                | AdministeredWork::Restore { .. }
                | AdministeredWork::Link { .. },
                _,
            ) => {}
        }
    }

    fn report_administered(
        &mut self,
        work: AdministeredWork,
        error: AdministratorError,
        cx: &mut Context<Self>,
    ) {
        let current = self.still_named(&work);
        self.leave_administered(&work);
        if matches!(error, AdministratorError::Declined) {
            log::info!("Administrator rights declined");
            return;
        }
        log::warn!("Failed as administrator: {error}");
        let message = failure_message(&error);
        let unnamed = matches!(error, AdministratorError::Unnamed(_));
        let text = if unnamed {
            Some(crate::format::error_detail(&error.to_string(), cx.i18n()))
        } else {
            message.map(|message| cx.i18n().text(message).to_string())
        };
        let error = match error {
            AdministratorError::Failed(error) => CommandError::from(error),
            other => CommandError::Other(other.to_string()),
        };
        // Stopped midway, the folders say what was done.
        let replayed = matches!(
            work,
            AdministeredWork::Replay { .. } | AdministeredWork::Restore { .. }
        );
        if replayed || unnamed || message == Some(Message::AdministratorLost) {
            self.refresh_all_tabs(cx);
        }
        match &work {
            AdministeredWork::Rename { .. } => {
                // A name typed in place has no room for words, and its field may be gone.
                let told = if current {
                    self.rename_error =
                        Some(message.unwrap_or_else(|| crate::errors::rename_message(&error)));
                    self.rename_shake_id = self.rename_shake_id.wrapping_add(1);
                    !self.inline_rename && !unnamed
                } else {
                    message != Some(Message::AdministratorLost) && !unnamed
                };
                if let Some(text) = text.filter(|_| !told) {
                    self.toast(ToastKind::Error, Message::ToastFailed, text, 0, cx);
                }
            }
            AdministeredWork::Create { .. }
            | AdministeredWork::Restore { .. }
            | AdministeredWork::Link { .. } => {
                let detail = text.unwrap_or_else(|| error.to_string());
                self.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx);
            }
            AdministeredWork::Replay { replay, .. } => {
                let (told, detail) = match replay {
                    Replay::Undo => crate::errors::undo_failure(&error),
                    Replay::Redo => crate::errors::redo_failure(&error),
                };
                self.toast(ToastKind::Error, told, text.unwrap_or(detail), 0, cx);
            }
        }
    }

    /// Asks about an Undo or a Redo an administrator can do: None, else its result to report.
    #[allow(clippy::type_complexity)]
    pub(super) fn ask_to_replay<T, E>(
        &mut self,
        result: Result<Result<T, (CommandError, Option<Box<AdministeredEntry>>)>, E>,
        replay: Replay,
        window: Option<WindowId>,
        cx: &mut Context<Self>,
    ) -> Option<Result<Result<T, CommandError>, E>> {
        match result {
            Ok(Err((_, Some(entry)))) if self.offers_administrator() => {
                let entry = *entry;
                self.ask_administrator(AdministeredWork::Replay { entry, replay }, window, cx);
                None
            }
            Ok(result) => Some(Ok(result.map_err(|(error, _)| error))),
            Err(error) => Some(Err(error)),
        }
    }

    /// Lets go of the administrator that created an item, unless `path` is that item.
    pub(super) fn keep_administrator_for(&mut self, path: Option<&str>) {
        self.created_as_administrator
            .take_if(|agreement| Some(agreement.path.as_str()) != path);
    }
}

/// After an Undo or a Redo that failed, off the UI thread: with the entry an administrator can
/// replay, or with what its proofs refuse.
pub(super) fn replayable(
    history: &oxyde_fs::models::HistoryManager,
    replay: Replay,
    error: CommandError,
) -> (CommandError, Option<Box<AdministeredEntry>>) {
    if !crate::errors::rights_refused(&error) {
        return (error, None);
    }
    match administered::replayable(history, replay) {
        Ok(entry) => (error, entry.map(Box::new)),
        Err(refused) => (refused, None),
    }
}

#[cfg(test)]
#[path = "administered/tests/agreement.rs"]
mod tests;
