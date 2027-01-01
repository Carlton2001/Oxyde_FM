use super::main_windows::presence::FRESH;
use super::{drive_watchers, OxydeApp, ToastKind};
use crate::i18n::{I18nContext, Message};
use crate::paths::{path_within, paths_match};
use crate::platform::{holds_system_folder, is_system_folder};
use gpui::*;
mod absences;
mod changes;
mod renewal;
pub(super) use changes::{size_change_queued, take_size_changes, SizeChanges};
pub use changes::{DirectoryChanges, DirectoryWatcher, WatcherChanges};
use std::collections::{HashMap, HashSet};
#[cfg(test)]
use std::sync::{Arc, Mutex};

pub(super) fn path_on_drive(path: &str, root: &str) -> bool {
    !root.is_empty() && path_within(std::path::Path::new(path), std::path::Path::new(root))
}

/// What a size measurement under way may take to see that it is cancelled.
const TRAVERSAL_END: std::time::Duration = std::time::Duration::from_secs(2);

/// Waits until the cancelled measurements let go of their flags, their handles closed.
/// Blocking.
fn wait_for_traversals(flags: &[std::sync::Arc<std::sync::atomic::AtomicBool>]) {
    let started = std::time::Instant::now();
    while flags
        .iter()
        .any(|flag| std::sync::Arc::strong_count(flag) > 1)
        && started.elapsed() < TRAVERSAL_END
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Whether the innermost mount holding `path` refuses writes. Under Linux, the list
/// hides most mounts: a read-only `/` leaves the writable `/home` or `/var/home` mounted
/// on it writable, and a link of `/` leads to where it points.
fn on_read_only_volume(path: &str, protection: &crate::platform::WriteProtection) -> bool {
    let linked = protection
        .links
        .iter()
        .filter_map(|(link, target)| {
            let rest = std::path::Path::new(path).strip_prefix(link).ok()?;
            let target = std::path::Path::new(target);
            let resolved = if rest.as_os_str().is_empty() {
                target.to_path_buf()
            } else {
                target.join(rest)
            };
            Some((link.len(), resolved))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, resolved)| resolved.to_string_lossy().into_owned());
    let path = linked.as_deref().unwrap_or(path);
    let holds = |point: &str| path_on_drive(path, point);
    // Most paths lie on no mount that refuses writes, which spares looking for the innermost.
    protection
        .mounts
        .iter()
        .any(|(point, read_only)| *read_only && holds(point))
        && protection
            .mounts
            .iter()
            .filter(|(point, _)| holds(point))
            .max_by_key(|(point, _)| std::path::Path::new(point).components().count())
            .is_some_and(|(_, read_only)| *read_only)
}

fn fixed_archive(root: &std::path::Path) -> bool {
    !oxyde_core::utils::archive::ArchiveFormat::from_path(root)
        .is_some_and(oxyde_core::utils::archive::ArchiveFormat::writable)
}

/// Wait before creating again a watcher that failed, unless the drives change.
const WATCHER_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether `path` is the folder whose permissions refuse writes, or an entry directly in
/// it, which cannot be renamed, moved or removed either.
fn in_denied_folder(denied: Option<&str>, path: &str) -> bool {
    denied.is_some_and(|folder| {
        paths_match(path, folder)
            || std::path::Path::new(path)
                .parent()
                .is_some_and(|parent| paths_match(&parent.to_string_lossy(), folder))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Writes {
    Allowed,
    /// Only the user's rights are missing, and the system can ask for an administrator's.
    Administrator,
    Refused,
}

impl OxydeApp {
    /// Whether nothing can be written at `path` shown in `pane_id`: its volume
    /// refuses writes, the pane browses an archive Oxyde cannot rewrite, or the
    /// permissions of the folder it shows refuse the user. Nor in a network listing, nor
    /// to the servers and shares it lists.
    pub(crate) fn is_read_only_location(&self, pane_id: &str, path: &str) -> bool {
        let tab = self.state.find_pane(pane_id).map(|pane| pane.active_tab());
        if tab.is_some_and(|tab| crate::paths::is_network_listing(&tab.path))
            || crate::paths::is_network_place(path)
        {
            return true;
        }
        let in_fixed_archive = tab
            .and_then(|tab| tab.archive_root.as_deref())
            .is_some_and(fixed_archive);
        let denied = tab.is_some_and(|tab| {
            in_denied_folder(tab.denied_folder.as_deref(), path)
                || tab.undeletable_entries.contains(path)
        });
        in_fixed_archive || denied || on_read_only_volume(path, &self.write_protection)
    }

    /// Whether nothing can be created, renamed, pasted, cut nor deleted at `path` shown in
    /// `pane_id`: as `is_read_only_location`, except where only the user's rights are missing
    /// and the system can ask for an administrator's.
    pub(crate) fn refuses_changes(&self, pane_id: &str, path: &str) -> bool {
        if !self.is_read_only_location(pane_id, path) {
            return false;
        }
        let in_reach = self.state.find_pane(pane_id).is_some_and(|pane| {
            let tab = pane.active_tab();
            tab.administrator_reach
                && in_denied_folder(tab.denied_folder.as_deref(), path)
                && !tab.undeletable_entries.contains(path)
                // Shown among others, it stays there; shown itself, it can be written in.
                && (paths_match(path, &tab.path) || !is_system_folder(std::path::Path::new(path)))
        });
        !in_reach
            || !self.offers_administrator()
            || on_read_only_volume(path, &self.write_protection)
    }

    /// Whether the read-only `folder` still lets its entries be deleted.
    pub(crate) fn only_deletes_in(&self, folder: &str) -> bool {
        let deletable = &self.write_protection.deletable;
        deletable.iter().any(|root| path_on_drive(folder, root))
    }

    /// Whether what `path` leads to, in a location that is read-only, can still be deleted.
    pub(crate) fn only_deletes(&self, path: &str) -> bool {
        std::path::Path::new(path)
            .parent()
            .is_some_and(|folder| self.only_deletes_in(&folder.to_string_lossy()))
    }

    /// Whether what is deleted at `path`, shown in `pane_id`, goes for good because only an
    /// administrator can delete it.
    pub(crate) fn administrator_deletes_for_good(&self, pane_id: &str, path: &str) -> bool {
        self.is_read_only_location(pane_id, path)
            && !self.refuses_changes(pane_id, path)
            && !self.only_deletes_in(path)
            && !crate::platform::platform().administrator_recycles()
    }

    /// Whether the selection of `tab` holds a folder the system needs, which no administrator
    /// is asked for.
    pub(crate) fn selects_system_folder(tab: &crate::workspace::TabState) -> bool {
        // Few folders hold one: a selection is not looked through elsewhere.
        holds_system_folder(std::path::Path::new(&tab.path))
            && tab
                .selected_paths
                .iter()
                .any(|path| is_system_folder(std::path::Path::new(path)))
    }

    /// Whether nothing can be written into the folder `path`, wherever it is
    /// shown: its volume refuses writes, it lies in an archive a tab browses
    /// and Oxyde cannot rewrite, or a tab listing it, or its parent, found its
    /// permissions refuse the user, where the system can ask for no administrator. A folder no
    /// tab lists, as in the sidebar, is not checked here: the operation reports it. Nothing is
    /// written into a network place.
    pub(crate) fn refuses_writes(&self, path: &str) -> bool {
        self.writes_into(path) == Writes::Refused
    }

    /// Whether writing into the folder `path`, or taking from it, needs an administrator.
    pub(crate) fn needs_administrator(&self, path: &str) -> bool {
        self.writes_into(path) == Writes::Administrator
    }

    fn writes_into(&self, path: &str) -> Writes {
        if crate::paths::is_network_place(path) || on_read_only_volume(path, &self.write_protection)
        {
            return Writes::Refused;
        }
        let (mut in_fixed_archive, mut denied, mut in_reach) = (false, false, false);
        self.visit_tabs(|tab| {
            in_fixed_archive |= tab.archive_root.as_deref().is_some_and(|root| {
                fixed_archive(root) && path_on_drive(path, &root.to_string_lossy())
            });
            if tab
                .denied_folder
                .as_deref()
                .is_some_and(|folder| paths_match(path, folder))
            {
                denied = true;
                in_reach |= tab.administrator_reach;
            }
            if tab.denied_subfolders.contains(path) {
                denied = true;
                in_reach |= tab.reachable_subfolders.contains(path);
            }
        });
        match (in_fixed_archive, denied) {
            (true, _) => Writes::Refused,
            (false, false) => Writes::Allowed,
            (false, true) if in_reach && self.offers_administrator() => Writes::Administrator,
            (false, true) => Writes::Refused,
        }
    }

    /// Whether an administrator cannot write `paths`: what a phone holds is not copied as
    /// files are.
    pub(crate) fn only_for_the_user(&self, paths: &[String]) -> bool {
        let platform = crate::platform::platform();
        paths.iter().any(|path| platform.is_portable_path(path))
    }

    /// Whether `paths` stay in their archive when moved to `target`: an administrator only
    /// copies what it holds.
    pub(crate) fn stays_in_archive(&self, paths: &[String], target: &str) -> bool {
        self.needs_administrator(target) && self.any_in_archive(paths)
    }

    /// Whether an archive open in a tab holds one of `paths`.
    pub(crate) fn any_in_archive(&self, paths: &[String]) -> bool {
        let mut in_archive = false;
        self.visit_tabs(|tab| {
            in_archive |= tab.archive_root.as_deref().is_some_and(|root| {
                let root = root.to_string_lossy();
                paths
                    .iter()
                    .any(|path| path_on_drive(path, &root) && !paths_match(path, &root))
            });
        });
        in_archive
    }

    fn visit_tabs(&self, mut visit: impl FnMut(&crate::workspace::TabState)) {
        let mut visit = |pane: &crate::workspace::PaneState| pane.tabs.iter().for_each(&mut visit);
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut visit);
        }
    }
}

/// The innermost drive holding `path`: under Linux, `/` holds every other mount.
pub(super) fn drive_of<'a>(
    path: &str,
    drives: &'a [oxyde_platform_api::models::DriveInfo],
) -> Option<&'a oxyde_platform_api::models::DriveInfo> {
    drives
        .iter()
        .filter(|drive| path_on_drive(path, &drive.path))
        .max_by_key(|drive| std::path::Path::new(&drive.path).components().count())
}

pub(super) struct DriveRefreshSchedule {
    revision: u64,
    next: std::time::Instant,
    last: std::time::Instant,
    retries: usize,
    fallback: std::time::Duration,
    /// Whether a main window could be seen at the last check.
    seen: bool,
    pub(super) details_due: bool,
}

impl DriveRefreshSchedule {
    pub(super) fn new(native: bool, now: std::time::Instant) -> Self {
        Self {
            revision: 0,
            next: now,
            last: now,
            retries: 0,
            fallback: std::time::Duration::from_secs(if native { 30 } else { 2 }),
            seen: true,
            details_due: false,
        }
    }

    /// Interface arrival can precede drive-letter assignment: retry briefly. While no window
    /// is `seen`, the periodic survey comes ten times less often, and as soon as one is again.
    pub(super) fn due(&mut self, revision: u64, seen: bool, now: std::time::Instant) -> bool {
        if seen && !self.seen {
            self.next = self.next.min(self.last + FRESH);
        }
        self.seen = seen;
        let event = self.revision != revision;
        let periodic = self.retries == 0;
        if event {
            self.revision = revision;
            self.retries = 5;
            self.next = now;
        }
        if now < self.next {
            return false;
        }
        self.details_due = event || periodic;
        let delay = if self.retries > 0 {
            let delays = [150, 350, 750, 1500, 3000];
            let delay = std::time::Duration::from_millis(delays[5 - self.retries]);
            self.retries -= 1;
            delay
        } else if seen {
            self.fallback
        } else {
            self.fallback * 10
        };
        self.last = now;
        self.next = now + delay;
        true
    }
}

/// What follows mounting a volume from the sidebar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterMount {
    /// Opens it in the pane, as a click on its row.
    Open,
    NewTab,
    /// Mounts it only, as « Mount » in its menu.
    Stay,
}

/// A volume just mounted, with the drives and volumes the system lists then.
pub(super) struct Mounted {
    path: String,
    drives: Vec<oxyde_platform_api::models::DriveInfo>,
    unmounted: Vec<crate::platform::UnmountedVolume>,
}

impl Mounted {
    pub(super) fn survey(path: String) -> Self {
        Self {
            path,
            drives: oxyde_fs::commands::system::get_drives(Some(false)),
            unmounted: crate::platform::platform().volumes().unmounted(),
        }
    }
}

fn merge_drive_roots(
    roots: Vec<oxyde_platform_api::models::DriveInfo>,
    current: &[oxyde_platform_api::models::DriveInfo],
) -> Vec<oxyde_platform_api::models::DriveInfo> {
    roots
        .into_iter()
        .map(|root| {
            current
                .iter()
                .find(|old| paths_match(&old.path, &root.path) && old.drive_type == root.drive_type)
                .cloned()
                .unwrap_or(root)
        })
        .collect()
}

/// Whether `new` holds other volumes than `old`, or the same in another state.
fn other_volumes(
    old: &[oxyde_platform_api::models::DriveInfo],
    new: &[oxyde_platform_api::models::DriveInfo],
) -> bool {
    old.len() != new.len()
        || new.iter().any(|new| {
            !old.iter().any(|old| {
                (&old.path, &old.drive_type, &old.label, &old.file_system)
                    == (&new.path, &new.drive_type, &new.label, &new.file_system)
                    && (old.total_bytes, old.locked) == (new.total_bytes, new.locked)
            })
        })
}

/// The paths of `old` that `new` no longer has.
fn missing_roots(
    old: &[oxyde_platform_api::models::DriveInfo],
    new: &[oxyde_platform_api::models::DriveInfo],
) -> Vec<String> {
    old.iter()
        .filter(|old| !new.iter().any(|new| paths_match(&new.path, &old.path)))
        .map(|drive| drive.path.clone())
        .collect()
}

/// The drives of `old` that show something else in `new`: another disc, if any, or files that
/// BitLocker locked or unlocked meanwhile.
fn changed_volumes(
    old: &[oxyde_platform_api::models::DriveInfo],
    new: &[oxyde_platform_api::models::DriveInfo],
) -> Vec<String> {
    old.iter()
        .filter(|old| {
            // An empty drive, or one not read yet, has no file system.
            let disc = old.drive_type == "cdrom" && old.file_system.is_some();
            new.iter()
                .find(|new| paths_match(&new.path, &old.path))
                .is_some_and(|new| {
                    new.locked != old.locked
                        || disc
                            && (&new.label, &new.file_system, new.total_bytes)
                                != (&old.label, &old.file_system, old.total_bytes)
                })
        })
        .map(|drive| drive.path.clone())
        .collect()
}

impl OxydeApp {
    /// Stops the measurements and searches on the drive at `root`, whose open folders
    /// would keep it busy; the sizes button stays on. Returns the flags of the
    /// measurements, for `wait_for_traversals`.
    fn stop_traversals_on(
        &mut self,
        root: &str,
        cx: &mut Context<Self>,
    ) -> Vec<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        let mut flags = Vec::new();
        let (mut searches, mut duplicates) = (Vec::new(), Vec::new());
        for workspace in self.workspaces_mut() {
            workspace.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    if path_on_drive(&tab.path, root) {
                        flags.extend(tab.folder_sizes.cancellation.clone());
                        tab.leave_folder_sizes();
                    }
                    if tab
                        .quick_search
                        .as_ref()
                        .is_some_and(|search| search.running && path_on_drive(&search.root, root))
                    {
                        searches.push(tab.id.clone());
                    }
                    let searched = super::duplicate_tab::parse_duplicates_path(&tab.path);
                    if searched.is_some_and(|(roots, _)| {
                        roots.iter().any(|folder| path_on_drive(folder, root))
                    }) {
                        duplicates.push(tab.id.clone());
                    }
                }
            });
        }
        for id in searches {
            self.stop_quick_search(&id, cx);
        }
        for id in duplicates {
            self.stop_duplicate_search(&id, cx);
        }
        flags
    }

    /// Unmounts or ejects a drive offered by `Volumes::actions`.
    pub(crate) fn release_drive(&mut self, path: String, eject: bool, cx: &mut Context<Self>) {
        self.context_menus.clear();
        let volumes = crate::platform::platform().volumes();
        if self.ejecting_drive
            || !self.places.drives.iter().any(|drive| {
                let actions = volumes.actions(drive);
                drive.path == path
                    && if eject {
                        actions.eject
                    } else {
                        actions.unmount
                    }
            })
        {
            cx.notify();
            return;
        }
        self.ejecting_drive = true;
        self.drive_refresh_epoch = self.drive_refresh_epoch.wrapping_add(1);
        self.drive_details_task = None;
        self.sidebar_follow_task = None;
        self.pending_sidebar_requests.clear();
        self.put_off_subfolder_checks_on(&path, cx);
        let traversals = self.stop_traversals_on(&path, cx);
        let watchers = self.take_all_watchers();
        self.reconcile_watchers(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                use crate::platform::VolumeError;
                wait_for_traversals(&traversals);
                // Release watches and wait for their handles to close: an open handle keeps
                // the volume busy.
                for (watched_path, watcher) in watchers {
                    // A watch already gone (deleted folder) does not keep the volume busy.
                    if let Err(error) = watcher.release(&watched_path) {
                        log::warn!("Releasing watcher on {watched_path} failed: {error}");
                    }
                }
                let volumes = crate::platform::platform().volumes();
                if eject {
                    volumes.eject(&path)?
                } else {
                    volumes.unmount(&path)?
                }
                Ok::<_, VolumeError>((
                    oxyde_fs::commands::system::get_drives(Some(false)),
                    volumes.unmounted(),
                ))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.ejecting_drive = false;
                let error = match result {
                    Ok(Ok((drives, unmounted))) => {
                        // An unmounted partition comes back as a volume to mount.
                        this.places.unmounted_volumes = unmounted;
                        this.apply_drive_snapshot(drives, cx);
                        None
                    }
                    // The user dismissed the authentication dialog.
                    Ok(Err(crate::platform::VolumeError::Cancelled)) => None,
                    Ok(Err(crate::platform::VolumeError::Busy(holders))) if !holders.is_empty() => {
                        let mut args = crate::i18n::FluentArgs::new();
                        args.set("applications", holders.join(", "));
                        Some(
                            cx.i18n()
                                .text_with_args(Message::DriveHolders, &args)
                                .to_string(),
                        )
                    }
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(error) => Some(error.to_string()),
                };
                if let Some(error) = error {
                    let message = if eject {
                        Message::EjectDriveFailed
                    } else {
                        Message::UnmountDriveFailed
                    };
                    this.toast(ToastKind::Error, message, error, 0, cx);
                }
                this.reconcile_watchers(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Mounts a sidebar volume in the background, then opens it as `then` asks, in the pane
    /// active at the request. An encrypted one asks its password, unless the system keeps it.
    pub(crate) fn mount_volume(&mut self, id: String, then: AfterMount, cx: &mut Context<Self>) {
        self.context_menus.clear();
        if self.mounting_volume.is_some() || self.ejecting_drive {
            return;
        }
        let volume = (self.places.unmounted_volumes.iter())
            .find(|volume| volume.id == id)
            .cloned();
        self.mounting_volume = Some(id.clone());
        let origin_pane = self.state.active_pane_id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                let path = crate::platform::platform().volumes().mount(&id)?;
                Ok(Mounted::survey(path))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let (
                    Ok(Err(crate::platform::VolumeError::PasswordRequired(form))),
                    Some(volume),
                ) = (&result, volume)
                {
                    this.mounting_volume = None;
                    this.ask_volume_password(volume, *form, then, origin_pane, cx);
                    cx.notify();
                    return;
                }
                this.finish_mount(result, then, origin_pane, cx)
            });
        })
        .detach();
    }

    /// Shows a volume just mounted, and opens it as `then` asks in `pane`, or says why it is
    /// not mounted.
    pub(super) fn finish_mount(
        &mut self,
        result: Result<Result<Mounted, crate::platform::VolumeError>, tokio::task::JoinError>,
        then: AfterMount,
        pane: String,
        cx: &mut Context<Self>,
    ) {
        use crate::platform::VolumeError;
        self.mounting_volume = None;
        let failure = match result {
            Ok(Ok(Mounted {
                path,
                drives,
                unmounted,
            })) => {
                self.drive_refresh_epoch = self.drive_refresh_epoch.wrapping_add(1);
                self.places.unmounted_volumes = unmounted;
                self.apply_drive_snapshot(drives, cx);
                self.reconcile_watchers(cx);
                if then != AfterMount::Stay {
                    self.sidebar_selected_path = Some(path.clone());
                    // The pane that asked, unless it was closed meanwhile.
                    let pane = if self.enter_window_of_pane(&pane) {
                        pane
                    } else {
                        self.state.active_pane_id.clone()
                    };
                    if then == AfterMount::NewTab {
                        self.add_tab(&pane, path, false, cx);
                    } else {
                        self.navigate_to(&pane, path, cx);
                    }
                }
                None
            }
            // The user dismissed the authentication dialog.
            Ok(Err(VolumeError::Cancelled)) => None,
            Ok(Err(VolumeError::WindowsHibernated)) => {
                Some((Message::DriveMountHibernated, String::new()))
            }
            Ok(Err(VolumeError::SharesNothing)) => {
                Some((Message::DriveSharesNothing, String::new()))
            }
            Ok(Err(VolumeError::NoFileSystem)) => Some((Message::DriveNoFileSystem, String::new())),
            Ok(Err(VolumeError::Busy(holders))) if !holders.is_empty() => {
                Some((Message::DriveHeld, holders.join(", ")))
            }
            Ok(Err(error)) => Some((Message::DriveMountFailed, error.to_string())),
            Err(error) => Some((Message::DriveMountFailed, error.to_string())),
        };
        if let Some((message, detail)) = failure {
            self.toast(ToastKind::Error, message, detail, 0, cx);
        }
        cx.notify();
    }

    pub(super) fn start_drive_refresh_task(&mut self, cx: &mut Context<Self>) {
        let h = self.handle.clone().expect("handle set");
        let mut presence = self.presence.follow();
        self._drive_refresh_task = Some(cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let revision =
                    std::sync::Arc::new(oxyde_core::utils::change_signal::ChangeSignal::new());
                let registration_revision = revision.clone();
                let registration = tokio::task::spawn_blocking(move || {
                    crate::platform::platform()
                        .volumes()
                        .watch(registration_revision)
                })
                .await;
                let _registration = match registration {
                    Ok(Ok(guard)) => guard,
                    Ok(Err(error)) => {
                        log::warn!("Drive notifications unavailable: {error}");
                        None
                    }
                    Err(error) => {
                        log::warn!("Drive notification worker failed: {error}");
                        None
                    }
                };
                // A drive missing for a moment keeps its tabs and their history.
                let mut absences = absences::DriveAbsences::default();
                let mut portable_absences = absences::DriveAbsences::default();
                let mut schedule = drive_watchers::DriveRefreshSchedule::new(
                    _registration.is_some(),
                    std::time::Instant::now(),
                );
                loop {
                    let paused = h.update(&mut cx, |this, _| this.ejecting_drive);
                    let observed = revision.value();
                    let seen = presence.seen();
                    if !paused && schedule.due(observed, seen, std::time::Instant::now()) {
                        let details_due = schedule.details_due;
                        let (epoch, policy_revision) = h.update(&mut cx, |this, _| {
                            (
                                this.drive_refresh_epoch,
                                this.trash_delete_policy.revision(),
                            )
                        });
                        if let Ok((roots, unmounted, portable, policies)) =
                            tokio::task::spawn_blocking(|| {
                                let roots = crate::platform::platform().volumes().roots();
                                let portable = crate::platform::platform().volumes().portable();
                                let unmounted = crate::platform::platform().volumes().unmounted();
                                super::drag::volumes::replace_mount_points(
                                    crate::platform::platform().volumes().mount_points(),
                                );
                                let policies = super::trash_settings::read_drive_policy(&roots);
                                let protection = crate::platform::platform()
                                    .volumes()
                                    .write_protection(&roots);
                                (roots, unmounted, portable, (policies, protection))
                            })
                            .await
                        {
                            h.update(&mut cx, |this, cx| {
                                if this.ejecting_drive
                                    || this.drive_refresh_epoch != epoch
                                    || revision.value() != observed
                                {
                                    return;
                                }
                                let mut roots = roots;
                                let back: Vec<String> = absences
                                    .missing()
                                    .filter(|path| {
                                        roots.iter().any(|root| paths_match(&root.path, path))
                                    })
                                    .map(str::to_owned)
                                    .collect();
                                let missing: Vec<_> = this
                                    .places
                                    .drives
                                    .iter()
                                    .filter(|old| {
                                        !roots.iter().any(|root| paths_match(&root.path, &old.path))
                                    })
                                    .cloned()
                                    .collect();
                                // Still shown for a moment, but another may come back.
                                let gone: Vec<_> =
                                    missing.iter().map(|drive| drive.path.clone()).collect();
                                this.close_format_prompt_on(&gone, cx);
                                roots.extend(absences.still_shown(
                                    missing,
                                    |old| old.path.as_str(),
                                    std::time::Instant::now(),
                                ));
                                let changed = roots.len() != this.places.drives.len()
                                    || roots.iter().any(|root| {
                                        !this.places.drives.iter().any(|old| {
                                            old.path == root.path
                                                && old.drive_type == root.drive_type
                                        })
                                    });
                                if changed {
                                    this.drive_refresh_epoch =
                                        this.drive_refresh_epoch.wrapping_add(1);
                                }
                                // apply_drive_roots rebuilds the sidebar for the drives only.
                                if this.places.unmounted_volumes != unmounted {
                                    this.places.unmounted_volumes = unmounted;
                                    this.refresh_sidebars();
                                    cx.notify();
                                }
                                this.apply_drive_roots(roots, cx);
                                this.apply_portable_devices(portable, &mut portable_absences, cx);
                                let (policies, protection) = policies;
                                if this.trash_delete_policy.replace(policy_revision, policies) {
                                    cx.notify();
                                }
                                if this.write_protection != protection {
                                    this.write_protection = protection;
                                    cx.notify();
                                }
                                if changed || details_due {
                                    this.refresh_disk_images(cx);
                                }
                                if changed || details_due || this.drive_details_task.is_none() {
                                    this.request_drive_details(cx);
                                }
                                let roots: Vec<_> = this
                                    .places
                                    .roots()
                                    .map(|drive| drive.path.clone())
                                    .collect();
                                for root in roots {
                                    this.request_sidebar_nodes(root, false, cx);
                                }
                                this.renew_returned_drives(&back, cx);
                                this.reconcile_watchers(cx);
                            });
                        }
                    }
                    // Woken by a notification, by a window seen again or no longer, or when
                    // the schedule is due; a release in
                    // progress, which defers every survey, is checked again shortly.
                    let wait = if paused {
                        std::time::Duration::from_millis(100)
                    } else {
                        schedule
                            .next
                            .saturating_duration_since(std::time::Instant::now())
                    };
                    let timer = cx.background_executor().timer(wait);
                    futures::future::select(
                        std::pin::pin!(timer),
                        futures::future::select(
                            std::pin::pin!(revision.changed()),
                            std::pin::pin!(presence.changed()),
                        ),
                    )
                    .await;
                }
            }
        }));
    }
    /// Follows what the clipboard offers Paste, from the changes it tells (Linux).
    #[cfg(not(target_os = "windows"))]
    fn watch_clipboard(&mut self, app: Entity<Self>, cx: &mut Context<Self>) {
        self._clipboard_subscription = Some(cx.on_clipboard_change(move |cx| {
            app.update(cx, |this, cx| this.note_clipboard(cx));
        }));
        self.note_clipboard(cx);
    }

    pub fn start_watcher_task(&mut self, cx: &mut Context<Self>) {
        self.follow_places(cx);
        self.start_calendar_task(cx);
        self.refresh_disk_images(cx);
        let changes = self.watcher_changes.clone();
        let h = self.handle.clone().expect("handle set");
        #[cfg(not(target_os = "windows"))]
        self.watch_clipboard(h.clone(), cx);
        self._watcher_task = Some(cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    let offered = tokio::task::spawn_blocking(|| {
                        let clipboard = crate::platform::platform().file_clipboard();
                        (clipboard.has_file_format(), clipboard.has_image_format())
                    });
                    let (clipboard_has_files, clipboard_has_image) =
                        offered.await.unwrap_or_default();
                    h.update(&mut cx, |this, cx| {
                        // Files another file manager copied, from the types its offer announced.
                        let clipboard_has_files = clipboard_has_files
                            || crate::platform::platform()
                                .file_clipboard()
                                .external_files_types()
                                .iter()
                                .any(|mime_type| cx.clipboard_offers(mime_type));
                        if this.clipboard_has_files != clipboard_has_files {
                            this.clipboard_has_files = clipboard_has_files;
                            cx.notify();
                        }
                        // On Linux the types the clipboard announces tell it.
                        if cfg!(target_os = "windows")
                            && this.clipboard_has_image != clipboard_has_image
                        {
                            this.clipboard_has_image = clipboard_has_image;
                            cx.notify();
                        }
                    });
                    // Changes wait in the queue while a drive is being released.
                    let ejecting = h.update(&mut cx, |this, _| this.ejecting_drive);
                    let changed = if ejecting {
                        HashMap::new()
                    } else if let Ok(mut q) = changes.lock() {
                        std::mem::take(&mut *q)
                    } else {
                        HashMap::new()
                    };
                    if !changed.is_empty() {
                        h.update(&mut cx, |this, cx| {
                            if this.ejecting_drive {
                                return;
                            }
                            this.renew_gone_watchers(&changed, cx);
                            // The tree's folders are shared: read once for all windows.
                            this.reread_sidebar_nodes(&changed, cx);
                            this.for_each_main_window(cx, |this, cx| {
                                // Reload every affected tab (active = full refresh, inactive = files only).
                                let mut reloads = Vec::new();
                                let mut size_updates = Vec::new();
                                this.state.layout.visit_panes_mut(&mut |p| {
                                    for (idx, tab) in p.tabs.iter_mut().enumerate() {
                                        let watched = tab.watched_path();
                                        if let Some(change) = changed.get(&watched) {
                                            tab.invalidate_folder_sizes(if change.all_sizes {
                                                None
                                            } else {
                                                Some(&change.children)
                                            });
                                            size_updates.push(tab.id.clone());
                                            if change.listing {
                                                tab.subfolder_checks.name(&change.children);
                                                reloads.push((
                                                    p.id.clone(),
                                                    idx,
                                                    tab.path.clone(),
                                                    tab.id.clone(),
                                                ));
                                            }
                                        }
                                    }
                                });
                                for (pane_id, tab_idx, path, id) in reloads {
                                    if this.pending_file_requests.contains_key(&id) {
                                        this.watcher_pending_listings.insert(id);
                                    } else {
                                        this.request_tab_listing(
                                            &pane_id, tab_idx, path, false, cx,
                                        );
                                    }
                                }
                                for id in size_updates {
                                    this.schedule_folder_sizes(&id, cx);
                                }
                            });
                            // A published size can become provisional even while
                            // another scan already owns this tab's scheduler.
                            cx.notify();
                        });
                    }
                    h.update(&mut cx, |this, cx| {
                        this.follow_consulted_groups(&changed, cx)
                    });
                }
            }
        }));
    }

    pub(super) fn apply_drive_roots(
        &mut self,
        roots: Vec<oxyde_platform_api::models::DriveInfo>,
        cx: &mut Context<Self>,
    ) {
        let drives = merge_drive_roots(roots, &self.places.drives);
        self.apply_drive_snapshot(drives, cx);
    }

    pub(super) fn request_drive_details(&mut self, cx: &mut Context<Self>) {
        let epoch = self.drive_refresh_epoch;
        // A slow reading ends rather than start over at each survey, which would never
        // show what it finds. Another follows, for what changed since it began.
        if let Some((_, again)) = self
            .drive_details_reading
            .as_mut()
            .filter(|(reading, _)| *reading == epoch)
        {
            *again = true;
            return;
        }
        self.drive_details_reading = Some((epoch, false));
        self.drive_details_task = Some(cx.spawn(async move |this, cx| {
            let details =
                tokio::task::spawn_blocking(|| crate::platform::platform().volumes().list(false))
                    .await;
            let _ = this.update(cx, |this, cx| {
                let again = this
                    .drive_details_reading
                    .take_if(|(reading, _)| *reading == epoch)
                    .is_some_and(|(_, again)| again);
                if this.ejecting_drive || this.drive_refresh_epoch != epoch {
                    return;
                }
                if let Ok(details) = details {
                    // Details may arrive late. They can enrich current mounts, never
                    // restore a disappeared drive or remove a newly discovered one.
                    let drives = this
                        .places
                        .drives
                        .iter()
                        .map(|current| {
                            details
                                .iter()
                                .find(|detail| paths_match(&current.path, &detail.path))
                                .cloned()
                                .unwrap_or_else(|| current.clone())
                        })
                        .collect();
                    this.apply_drive_snapshot(drives, cx);
                    this.reconcile_watchers(cx);
                }
                if again {
                    this.request_drive_details(cx);
                }
            });
        }));
    }

    pub(super) fn apply_drive_snapshot(
        &mut self,
        drives: Vec<oxyde_platform_api::models::DriveInfo>,
        cx: &mut Context<Self>,
    ) {
        self.drive_metadata_ready = true;
        if self.places.drives == drives {
            return;
        }
        let removed = missing_roots(&self.places.drives, &drives);
        self.forget_roots(&removed);
        let changed = changed_volumes(&self.places.drives, &drives);
        self.forget_roots(&changed);
        // Not when only the free space moved, as it does all the time.
        let other_volumes = other_volumes(&self.places.drives, &drives);
        self.close_format_prompt_on(&removed, cx);
        self.close_format_prompt_on(&changed, cx);
        self.places.drives = drives;
        self.renew_returned_drives(&changed, cx);
        // Inserted media or a new drive: try the failed watchers again at once.
        if other_volumes {
            self.failed_watchers.clear();
        }
        self.redirect_removed_drive_tabs(&removed, cx);
        self.refresh_sidebars();
        cx.notify();
    }

    /// Shows the phones and cameras a survey found. One missing for a moment, as it changes
    /// what it shares, keeps its tabs, as a drive does.
    fn apply_portable_devices(
        &mut self,
        mut devices: Vec<oxyde_platform_api::models::DriveInfo>,
        absences: &mut absences::DriveAbsences,
        cx: &mut Context<Self>,
    ) {
        let current = &self.places.portable_devices;
        let missing: Vec<_> = current
            .iter()
            .filter(|old| !devices.iter().any(|new| new.path == old.path))
            .cloned()
            .collect();
        devices.extend(absences.still_shown(
            missing,
            |device| device.path.as_str(),
            std::time::Instant::now(),
        ));
        if *current == devices {
            return;
        }
        let removed = missing_roots(current, &devices);
        self.forget_roots(&removed);
        self.places.portable_devices = devices;
        self.redirect_removed_drive_tabs(&removed, cx);
        self.refresh_sidebars();
        cx.notify();
    }

    /// Drops what the sidebar remembers of the drives and devices `removed`.
    fn forget_roots(&mut self, removed: &[String]) {
        let retained = |path: &str| !removed.iter().any(|root| path_on_drive(path, root));
        for state in self.workspaces_mut() {
            state.expanded_paths.retain(|path| retained(path));
        }
        self.places.sidebar_nodes.retain(|path, _| retained(path));
        std::sync::Arc::make_mut(&mut self.folder_has_subdirs).retain(|path, _| retained(path));
        self.pending_sidebar_requests
            .retain(|path, _| retained(path));
        // An « Expand all » walk on a removed drive must not bring its folders back.
        self.sidebar_bulk_expands.retain(|root, cancel| {
            let keep = retained(root);
            if !keep {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            keep
        });
        if self
            .sidebar_selected_path
            .as_deref()
            .is_some_and(|path| !retained(path))
        {
            self.sidebar_selected_path = None;
        }
    }

    pub fn reconcile_watchers(&mut self, cx: &mut Context<Self>) {
        // Here as every closed tab and window comes this way.
        self.cancel_closed_connections();
        // Followed for a file chooser alone, the drives watch nothing: only a browsing
        // Oxyde reads the changes.
        if self.ejecting_drive || !self.drive_metadata_ready || !self.browsing {
            return;
        }
        let mut needed = HashSet::new();
        let mut recursive_paths = HashSet::new();
        let mut tab_ids = HashSet::new();
        let mut visit = |pane: &crate::workspace::PaneState| {
            tab_ids.extend(pane.tabs.iter().map(|tab| tab.id.clone()));
            recursive_paths.extend(
                pane.tabs
                    .iter()
                    .filter(|tab| tab.shows_folder_sizes())
                    .map(|tab| tab.path.clone()),
            );
            needed.extend(
                pane.tabs
                    .iter()
                    .filter(|tab| {
                        // Virtual locations have no directory to watch: the attempt would
                        // fail and be logged again at every reconciliation.
                        !tab.is_tool()
                            && !tab.path.is_empty()
                            && !tab.path.contains("://")
                            && tab.path != "__network_vincinity__"
                    })
                    .map(|tab| tab.watched_path()),
            );
            needed.extend(pane.tabs.iter().flat_map(|tab| tab.consulted_folders()));
        };
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut visit);
        }
        self.watcher_pending_listings
            .retain(|id| tab_ids.contains(id));
        for workspace in self.workspaces() {
            needed.extend(workspace.expanded_paths.iter().cloned());
        }
        needed.extend(self.places.drives.iter().map(|drive| drive.path.clone()));
        // Not a directory: only its distributions can be watched.
        needed.remove(crate::platform::WSL_ROOT);
        // Nor does a phone report its changes.
        needed.retain(|path| !crate::platform::platform().is_portable_path(path));
        let wanted: HashMap<_, _> = needed
            .into_iter()
            .map(|path| {
                let polling = drive_of(&path, &self.places.drives)
                    .is_some_and(|drive| crate::platform::platform().volumes().polls(drive));
                let recursive = recursive_paths.contains(&path);
                (path, (polling, recursive))
            })
            .collect();
        self.pending_watchers
            .retain(|path, (_, polling, recursive)| {
                wanted.get(path) == Some(&(*polling, *recursive))
            });
        let obsolete: Vec<_> = self
            ._path_watchers
            .iter()
            .filter(|(path, watcher)| {
                wanted.get(*path) != Some(&(watcher.polling, watcher.recursive))
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in obsolete {
            if let Some(watcher) = self._path_watchers.remove(&path) {
                cx.background_executor()
                    .spawn(async move {
                        let _ = watcher.release(&path);
                    })
                    .detach();
            }
        }
        self.failed_watchers
            .retain(|path, _| wanted.contains_key(path));
        self.gone_folders.retain(|path| wanted.contains_key(path));
        self.watchers_to_relist
            .retain(|path| wanted.contains_key(path));
        for (path, (polling, recursive)) in wanted {
            if self._path_watchers.contains_key(&path) || self.pending_watchers.contains_key(&path)
            {
                continue;
            }
            if self
                .failed_watchers
                .get(&path)
                .is_some_and(|failed| failed.elapsed() < WATCHER_RETRY)
            {
                continue;
            }
            self.next_watcher_request = self.next_watcher_request.wrapping_add(1);
            let request = self.next_watcher_request;
            self.pending_watchers
                .insert(path.clone(), (request, polling, recursive));
            let changes = self.watcher_changes.clone();
            // Folders of one polled volume share its polling thread.
            let volume = drive_of(&path, &self.places.drives)
                .filter(|_| polling)
                .map(|drive| drive.path.clone());
            cx.spawn(async move |this, cx| {
                let worker_path = path.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        DirectoryWatcher::create(
                            &worker_path,
                            volume.as_deref(),
                            recursive,
                            changes,
                        )
                    })
                    .await;
                let error = result.as_ref().err().map(ToString::to_string);
                let mut result = result.ok();
                let _ = this.update(cx, |this, cx| {
                    if !this.ejecting_drive
                        && this.pending_watchers.get(&path) == Some(&(request, polling, recursive))
                    {
                        this.pending_watchers.remove(&path);
                        let installed = result.is_some();
                        if let Some(watcher) = result.take() {
                            this._path_watchers.insert(path.clone(), watcher);
                            this.failed_watchers.remove(&path);
                        } else if let Some(error) = &error {
                            // Logged once until the path can be watched again.
                            if this
                                .failed_watchers
                                .insert(path.clone(), std::time::Instant::now())
                                .is_none()
                            {
                                log::warn!("Cannot watch {path}: {error}");
                            }
                        }
                        this.watch_renewed(&path, installed);
                        {
                            let mut ids = Vec::new();
                            for workspace in this.workspaces() {
                                workspace.layout.visit_panes(&mut |pane| {
                                    ids.extend(
                                        pane.tabs
                                            .iter()
                                            .filter(|tab| {
                                                tab.path == path && tab.shows_folder_sizes()
                                            })
                                            .map(|tab| tab.id.clone()),
                                    );
                                });
                            }
                            for id in ids {
                                this.resume_folder_sizes_after_watcher(
                                    &id,
                                    installed && recursive,
                                    cx,
                                );
                            }
                        }
                    }
                });
                if let Some(watcher) = result {
                    cx.background_executor()
                        .spawn(async move {
                            let _ = watcher.release(&path);
                        })
                        .await;
                }
            })
            .detach();
        }
    }

    pub(super) fn redirect_removed_drive_tabs(
        &mut self,
        removed: &[String],
        cx: &mut Context<Self>,
    ) {
        if removed.is_empty() {
            return;
        }
        let fallback = dirs::home_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .filter(|path| !removed.iter().any(|root| path_on_drive(path, root)))
            .or_else(|| self.places.drives.first().map(|drive| drive.path.clone()))
            .unwrap_or_else(|| std::path::MAIN_SEPARATOR.to_string());
        self.for_each_main_window(cx, |this, cx| {
            let requests = redirect_tabs(&mut this.state, removed, &fallback);
            for (pane, index, path) in requests {
                this.request_tab_files(&pane, index, path, true, cx);
            }
            this.sidebar_follow_path = None;
        });
        // The session kept while a file chooser is alone lists its tabs once shown.
        if let Some(fields) = self.windowless.as_mut() {
            let _ = redirect_tabs(fields.state_mut(), removed, &fallback);
        }
        self.save_workspace(cx);
    }
}

fn redirect_tabs(
    state: &mut super::WorkspaceState,
    removed: &[String],
    fallback: &str,
) -> Vec<(String, usize, String)> {
    let affected = |path: &str| {
        let search_root = super::search::parse_search_path(path).map(|(root, _)| root);
        let path = search_root.as_deref().unwrap_or(path);
        removed.iter().any(|root| path_on_drive(path, root))
    };
    let mut requests = Vec::new();
    state.layout.visit_panes_mut(&mut |pane| {
        for (index, tab) in pane.tabs.iter_mut().enumerate() {
            tab.back_stack.retain(|path| !affected(path));
            tab.forward_stack.retain(|path| !affected(path));
            // Reads its files again: those of the drive are gone, for now.
            if tab.is_duplicates() {
                requests.push((pane.id.clone(), index, tab.path.clone()));
                continue;
            }
            if !affected(&tab.path) {
                continue;
            }
            tab.reset_folder_sizes();
            tab.path = fallback.to_owned();
            tab.search_revision = tab.search_revision.wrapping_add(1);
            tab.results = None;
            tab.search_input = None;
            tab.search_text.clear();
            tab.pending_reveal = None;
            if let Some(search) = tab.quick_search.take() {
                search
                    .cancellation
                    .0
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            tab.clear_files();
            tab.selected_paths.clear();
            tab.selection_anchor = None;
            tab.load_status = crate::workspace::TabLoadStatus::Loading;
            requests.push((pane.id.clone(), index, tab.path.clone()));
        }
    });
    requests
}

#[cfg(all(test, not(target_os = "windows")))]
#[path = "drive_watchers/tests/polling.rs"]
mod polling_tests;

#[cfg(test)]
#[path = "drive_watchers/tests/renewal.rs"]
mod renewal_tests;

#[cfg(test)]
#[path = "drive_watchers/tests/eject.rs"]
mod eject_tests;

#[cfg(test)]
#[path = "drive_watchers/tests/hidden_tabs.rs"]
mod hidden_tabs_tests;

#[cfg(test)]
#[path = "drive_watchers/tests/protected.rs"]
mod protected_tests;

#[cfg(test)]
#[path = "drive_watchers/tests/read_only.rs"]
mod read_only_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{LayoutNode, PaneState, TabState};

    #[::core::prelude::v1::test]
    fn native_notifications_refresh_without_waiting_for_periodic_check() {
        let now = std::time::Instant::now();
        let mut schedule = DriveRefreshSchedule::new(true, now);
        assert!(schedule.due(0, true, now));
        assert!(!schedule.due(0, true, now + std::time::Duration::from_secs(2)));
        assert!(schedule.due(1, true, now + std::time::Duration::from_secs(2)));
        assert!(schedule.details_due);
        assert!(!schedule.due(1, true, now + std::time::Duration::from_millis(2100)));
        assert!(schedule.due(1, true, now + std::time::Duration::from_millis(2200)));
        assert!(!schedule.details_due);
        // A second notification immediately restarts the retry burst.
        assert!(schedule.due(2, true, now + std::time::Duration::from_millis(2250)));
    }

    #[::core::prelude::v1::test]
    fn periodic_checks_continue_when_native_notifications_are_unavailable() {
        let now = std::time::Instant::now();
        let mut schedule = DriveRefreshSchedule::new(false, now);
        assert!(schedule.due(0, true, now));
        assert!(!schedule.due(0, true, now + std::time::Duration::from_secs(1)));
        assert!(schedule.due(0, true, now + std::time::Duration::from_secs(2)));
    }

    #[::core::prelude::v1::test]
    fn unseen_windows_space_the_periodic_survey_until_they_are_seen_again() {
        let start = std::time::Instant::now();
        let at = |seconds| start + std::time::Duration::from_secs(seconds);
        let mut schedule = DriveRefreshSchedule::new(true, start);
        assert!(schedule.due(0, true, at(0)));
        assert!(schedule.due(0, false, at(30)));
        assert!(!schedule.due(0, false, at(60)));
        // Seen again: a survey at once, with the drives' details, then the usual pace.
        assert!(schedule.due(0, true, at(90)));
        assert!(schedule.details_due);
        assert!(!schedule.due(0, true, at(91)));
        assert!(schedule.due(0, true, at(120)));
        // Hidden and shown quickly: the last survey is recent enough for a while.
        assert!(!schedule.due(0, false, at(121)));
        assert!(!schedule.due(0, true, at(122)));
        assert!(schedule.due(0, true, at(125)));
        // Unseen, a notification is still answered at once.
        assert!(schedule.due(1, false, at(126)));
    }

    #[::core::prelude::v1::test]
    fn quick_discovery_keeps_existing_details_and_adds_new_mounts_immediately() {
        let known = oxyde_platform_api::models::DriveInfo {
            path: "C:\\".into(),
            label: "System".into(),
            drive_type: "fixed".into(),
            total_bytes: 100,
            free_bytes: 50,
            media_type: Some("SSD".into()),
            physical_id: Some("Disk 0".into()),
            remote_path: None,
            file_system: None,
            volume_bytes: 0,
            volume_id: None,
            device: None,
            disk_model: None,
            locked: false,
        };
        let mut root = known.clone();
        root.total_bytes = 0;
        root.media_type = None;
        let mut usb = root.clone();
        usb.path = "E:\\".into();
        usb.drive_type = "removable".into();
        let snapshot = merge_drive_roots(vec![root, usb.clone()], std::slice::from_ref(&known));
        assert_eq!(snapshot, vec![known, usb]);
        // Absence from the quick snapshot removes the mount without waiting for details.
        assert!(merge_drive_roots(Vec::new(), &snapshot).is_empty());
    }

    #[::core::prelude::v1::test]
    fn free_space_alone_makes_no_other_volume() {
        let drive = |free_bytes, label: &str| oxyde_platform_api::models::DriveInfo {
            path: "E:\\".into(),
            label: label.into(),
            drive_type: "removable".into(),
            total_bytes: 100,
            free_bytes,
            media_type: None,
            physical_id: None,
            remote_path: None,
            file_system: None,
            volume_bytes: 0,
            volume_id: None,
            device: None,
            disk_model: None,
            locked: false,
        };
        assert!(!other_volumes(&[drive(50, "KEY")], &[drive(40, "KEY")]));
        assert!(other_volumes(&[drive(50, "KEY")], &[drive(50, "OTHER")]));
        assert!(other_volumes(&[], &[drive(50, "KEY")]));
    }

    #[::core::prelude::v1::test]
    fn removal_redirects_only_affected_tabs_and_cleans_their_history() {
        let root = std::env::temp_dir()
            .join("oxyde-removed-drive")
            .to_string_lossy()
            .into_owned();
        let fallback = std::env::temp_dir()
            .join("oxyde-fallback")
            .to_string_lossy()
            .into_owned();
        let mut first = TabState::new(
            "usb".into(),
            format!("{root}{}folder", std::path::MAIN_SEPARATOR),
        );
        first.back_stack = vec![root.clone(), fallback.clone()];
        first.filter_name = "keep filter".into();
        first.selected_paths.insert(first.path.clone());
        let mut pane = PaneState::new(first);
        pane.tabs
            .push(TabState::new("other".into(), fallback.clone()));
        let mut state = super::super::WorkspaceState::new();
        state.layout = LayoutNode::Pane(Box::new(pane));
        let requests = redirect_tabs(&mut state, &[root], &fallback);
        assert_eq!(requests.len(), 1);
        state.layout.visit_panes(&mut |pane| {
            assert_eq!(pane.tabs[0].id, "usb");
            assert_eq!(pane.tabs[0].path, fallback);
            assert_eq!(pane.tabs[0].back_stack, vec![fallback.clone()]);
            assert_eq!(pane.tabs[0].filter_name, "keep filter");
            assert!(pane.tabs[0].selected_paths.is_empty());
            assert_eq!(pane.tabs[1].id, "other");
            assert_eq!(pane.tabs[1].path, fallback);
        });
    }

    #[::core::prelude::v1::test]
    fn path_matching_does_not_confuse_neighboring_roots() {
        let root = std::env::temp_dir().join("usb");
        assert!(path_on_drive(
            &root.join("folder").to_string_lossy(),
            &root.to_string_lossy()
        ));
        assert!(!path_on_drive(
            &root.with_file_name("usb-other").to_string_lossy(),
            &root.to_string_lossy()
        ));
    }

    #[::core::prelude::v1::test]
    fn removing_search_root_cancels_and_redirects_its_tab() {
        let root = std::env::temp_dir()
            .join("search-drive")
            .to_string_lossy()
            .into_owned();
        let token = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut tab = TabState::new(
            "search".into(),
            super::super::search::search_path(&root, "us"),
        );
        tab.search_text = "us".into();
        tab.quick_search = Some(super::super::search::QuickSearchState {
            root: root.clone(),
            query: "us".into(),
            running: true,
            cancellation: Arc::new(super::super::search::SearchCancellation(token.clone())),
            ..Default::default()
        });
        tab.back_stack.push(tab.path.clone());
        let mut state = super::super::WorkspaceState::new();
        state.layout = LayoutNode::Pane(Box::new(PaneState::new(tab)));
        assert_eq!(redirect_tabs(&mut state, &[root], "fallback").len(), 1);
        assert!(token.load(std::sync::atomic::Ordering::Relaxed));
        let tab = state.find_tab_mut("search").unwrap();
        assert_eq!(tab.path, "fallback");
        assert!(tab.quick_search.is_none());
        assert!(tab.search_text.is_empty());
        assert!(tab.back_stack.is_empty());
    }

    #[::core::prelude::v1::test]
    fn usb_polling_detects_changes_and_can_be_released_before_removal() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_string_lossy().into_owned();
        let changes = Arc::new(Mutex::new(HashMap::new()));
        let watcher = DirectoryWatcher::create(&path, Some(&path), false, changes.clone()).unwrap();
        changes.lock().unwrap().clear();
        std::fs::create_dir(directory.path().join("new-folder")).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
        while changes.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(changes.lock().unwrap().contains_key(&path));
        watcher.release(&path).unwrap();
        directory.close().unwrap();
    }
}
