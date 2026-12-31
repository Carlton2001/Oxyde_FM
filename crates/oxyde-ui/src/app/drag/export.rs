//! Archive members dragged to another application. Released over one, the members are copied
//! out of their archive, as a copy into a folder, to a private staging folder that the
//! receiver reads. Nothing is written while the drag is under way, except small members on
//! Linux when an application hovered asks for them (`quickly_written`): in silence, and removed
//! if they are not dropped on it.
use super::super::{OxydeApp, ToastKind};
use crate::i18n::Message;
use crate::platform::StagingRecord;
use gpui::{Context, PromisedState, WeakEntity, WindowId};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, OpStatus};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long writing runs before the operations window shows it: the receiver shows
/// nothing meanwhile.
const PROGRESS_DELAY: Duration = Duration::from_secs(1);

/// How often a drag is looked at while it goes on.
const DRAG_WATCH: Duration = Duration::from_millis(200);

/// How long after the drop a receiver may still take the members another way.
#[cfg(not(target_os = "windows"))]
const ANOTHER_WAY: Duration = Duration::from_millis(1500);

/// The most that is written for an application that is only hovered: browsers wait for a second.
#[cfg(not(target_os = "windows"))]
const WRITTEN_ON_HOVER: u64 = 128 * 1024 * 1024;
#[cfg(not(target_os = "windows"))]
const COUNT_ON_HOVER: usize = 100;

/// Whether `members` are few and small files that `listed` tells, so that they are written
/// while an application is hovered.
#[cfg(not(target_os = "windows"))]
pub(super) fn quickly_written<'l>(
    members: &std::collections::HashSet<String>,
    listed: impl Iterator<Item = &'l oxyde_platform_api::models::FileEntry>,
) -> bool {
    if members.len() > COUNT_ON_HOVER {
        return false;
    }
    let mut sizes = HashMap::new();
    for file in listed {
        // Neither a folder, of an unknown size, nor a link, which may be left out and told.
        if members.contains(&file.path) && !file.is_dir && file.archive_member.is_none() {
            sizes.insert(file.path.as_str(), file.size);
        }
    }
    let total = sizes
        .values()
        .fold(0u64, |total, size| total.saturating_add(*size));
    sizes.len() == members.len() && total <= WRITTEN_ON_HOVER
}

/// A dragged item and where the receiver finds it.
#[derive(Clone, Debug)]
struct Item {
    source: String,
    /// The folder of the staging that takes it, for an archive member.
    group: Option<usize>,
    given: PathBuf,
}

/// What a drag out of an archive offers: the files it will write, and the others as
/// they are.
#[derive(Clone, Debug)]
pub(in crate::app) struct Export {
    staging: PathBuf,
    items: Vec<Item>,
}

/// Whether the name of `path` is that of a member of an archive. Reads nothing: a real file
/// in a folder named like an archive passes too.
pub(super) fn named_as_member(path: &str) -> bool {
    oxyde_core::utils::archive::split_virtual_path(path)
        .is_some_and(|(_, internal)| !internal.is_empty())
}

fn staging_root() -> Option<PathBuf> {
    // Not `/tmp` on Linux: kept in memory there, and out of sight of sandboxed receivers.
    #[cfg(not(target_os = "windows"))]
    let parent = oxyde_platform_api::app_paths::cache_dir()
        .or_else(|| oxyde_platform_api::app_paths::temporary_dir().ok());
    #[cfg(target_os = "windows")]
    let parent = oxyde_platform_api::app_paths::temporary_dir().ok();
    Some(parent?.join("oxyde-drops"))
}

/// Names that the file system would take for one another get folders of their own.
fn key(name: &str) -> String {
    if cfg!(target_os = "windows") {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

impl Export {
    /// None unless one of `paths` is a member of an archive, as `member` tells: real files
    /// are dragged as they are.
    pub(in crate::app) fn of(paths: &[String], member: impl Fn(&str) -> bool) -> Option<Self> {
        let offered = |path: &String| {
            Path::new(path).is_absolute() && !oxyde_core::utils::path_text::is_encoded(path)
        };
        if !paths.iter().all(offered) || !paths.iter().any(|path| member(path)) {
            return None;
        }
        let staging = staging_root()?.join(uuid::Uuid::new_v4().to_string());
        let mut taken: HashMap<String, usize> = HashMap::new();
        let items = paths
            .iter()
            .map(|source| {
                if !member(source) {
                    return Some(Item {
                        source: source.clone(),
                        group: None,
                        given: PathBuf::from(source),
                    });
                }
                let name = Path::new(source).file_name()?.to_str()?.to_owned();
                let group = taken.entry(key(&name)).or_insert(0);
                let item = Item {
                    source: source.clone(),
                    group: Some(*group),
                    given: staging.join(group.to_string()).join(name),
                };
                *group += 1;
                Some(item)
            })
            .collect::<Option<_>>()?;
        Some(Self { staging, items })
    }

    /// Whether real files go with the members: moving what is given would move them.
    #[cfg(not(target_os = "windows"))]
    pub(in crate::app) fn mixed(&self) -> bool {
        self.items.iter().any(|item| item.group.is_none())
    }

    /// Where the receiver will find each item, in the order dragged.
    #[cfg(any(target_os = "windows", test))]
    pub(in crate::app) fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|item| item.given.clone()).collect()
    }

    /// Blocking: an empty staging folder, the members to write there with the folder of
    /// each, and the record to note once they are.
    fn prepare(&mut self) -> std::io::Result<Prepared> {
        let root = self
            .staging
            .parent()
            .ok_or_else(|| std::io::Error::other("Staging has no parent"))?;
        crate::platform::file_drag::remove_stale_staging(root);
        std::fs::create_dir_all(root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))?;
        }
        // A second try, once unlocked, starts over.
        crate::platform::file_drag::remove_staging(&self.staging)?;
        std::fs::create_dir(&self.staging)?;
        let record = StagingRecord::begin(&self.staging)?;
        let mut members = Vec::new();
        let mut folders = HashMap::new();
        for item in &mut self.items {
            let Some(group) = item.group else {
                continue;
            };
            let source = PathBuf::from(&item.source);
            // A real file in a folder named like an archive stays where it is.
            if oxyde_core::utils::archive::resolve_virtual_path(&source)
                .is_none_or(|(_, internal)| internal.is_empty())
            {
                item.group = None;
                item.given = source;
                continue;
            }
            let folder = group.to_string();
            std::fs::create_dir_all(self.staging.join(&folder))?;
            folders.insert(source.clone(), PathBuf::from(folder));
            members.push(source);
        }
        Ok(Prepared {
            members,
            folders,
            record,
        })
    }

    /// Blocking: what was written, without the links left out of it.
    fn written(&self) -> Vec<PathBuf> {
        self.items
            .iter()
            .filter(|item| item.group.is_none() || item.given.symlink_metadata().is_ok())
            .map(|item| item.given.clone())
            .collect()
    }
}

/// A staging ready to be written.
struct Prepared {
    members: Vec<PathBuf>,
    folders: HashMap<PathBuf, PathBuf>,
    record: StagingRecord,
}

/// How writing the members ended.
enum End {
    Written,
    /// An archive asks for its password, told by the detail.
    Locked(String),
    Cancelled,
    Failed(String),
}

impl OxydeApp {
    /// Writes the members of `export`, then hands `done` what there is to give: nothing
    /// after a cancel or a failure, which are told. `receiver` tells what the receiver
    /// still waits for.
    pub(in crate::app) fn write_export(
        &mut self,
        export: Export,
        receiver: impl Fn() -> PromisedState + 'static,
        done: impl FnOnce(Vec<PathBuf>) + 'static,
        cx: &mut Context<Self>,
    ) {
        // Prompts and notices appear in the window the drag came from.
        let origin = self.reporting_window();
        #[cfg(not(target_os = "windows"))]
        let staging = export.staging.clone();
        cx.spawn(async move |this, cx| {
            let written = write(this, export, &receiver, origin, cx).await;
            #[cfg(not(target_os = "windows"))]
            let unsettled = !written.is_empty() && receiver() == PromisedState::Hovered;
            done(written);
            #[cfg(not(target_os = "windows"))]
            if unsettled && !dropped_on(&receiver, cx).await {
                remove(staging).await;
            }
        })
        .detach();
    }

    /// Copies `paths` into `folder`, which a receiver that writes them itself named: as a
    /// drop into that folder, with its questions.
    #[cfg(not(target_os = "windows"))]
    pub(in crate::app) fn extract_dragged(
        &mut self,
        paths: Vec<String>,
        folder: String,
        cx: &mut Context<Self>,
    ) {
        // A location that is no local path is not written to.
        if !Path::new(&folder).is_absolute() {
            self.report_notice((Message::DragExportFailed, folder), None);
            cx.notify();
            return;
        }
        self.prepare_file_operation(paths, folder, false, None, cx);
    }

    fn queue_export(
        &mut self,
        members: Vec<PathBuf>,
        folders: HashMap<PathBuf, PathBuf>,
        staging: PathBuf,
        origin: Option<WindowId>,
        cx: &mut Context<Self>,
    ) -> String {
        let mut op = FileOperation::new(FileOpType::Copy, members, Some(staging), None)
            .for_drag(folders)
            .with_the_users_rights();
        op.copy_name_suffix = crate::i18n::I18nContext::i18n(cx)
            .text(Message::CopyNameSuffix)
            .to_string();
        op.set_turbo(self.config.default_turbo_mode);
        // As `queue_archive_operation`: the runtime is that of the spawning task.
        let runtime = tokio::runtime::Handle::current();
        let id = self
            .file_ops
            .queue_operation_on(&runtime, self.history.clone(), op);
        self.operation_windows.insert(id.clone(), origin);
        cx.notify();
        id
    }
}

/// Waits until the drag no longer hovers applications.
async fn hovered(receiver: &dyn Fn() -> PromisedState, cx: &mut gpui::AsyncApp) {
    while receiver() == PromisedState::Hovered {
        cx.background_executor().timer(DRAG_WATCH).await;
    }
}

/// Whether what was written on hover was then dropped on an application that reads it.
#[cfg(not(target_os = "windows"))]
async fn dropped_on(receiver: &dyn Fn() -> PromisedState, cx: &mut gpui::AsyncApp) -> bool {
    hovered(receiver, cx).await;
    if receiver() == PromisedState::Waiting {
        cx.background_executor().timer(ANOTHER_WAY).await;
    }
    receiver() == PromisedState::Waiting
}

async fn remove(staging: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        if let Err(error) = crate::platform::file_drag::remove_staging(&staging) {
            log::warn!("Cannot remove drag staging {staging:?}: {error}");
        }
    })
    .await;
}

async fn write(
    this: WeakEntity<OxydeApp>,
    mut export: Export,
    receiver: &dyn Fn() -> PromisedState,
    origin: Option<WindowId>,
    cx: &mut gpui::AsyncApp,
) -> Vec<PathBuf> {
    let staging = export.staging.clone();
    loop {
        match receiver() {
            PromisedState::Waiting | PromisedState::Hovered => {}
            PromisedState::Abandoned => {
                cancelled(&this, origin, cx);
                break;
            }
            PromisedState::Taken | PromisedState::Cancelled => break,
        }
        let prepared = tokio::task::spawn_blocking(move || {
            let prepared = export.prepare();
            (export, prepared)
        })
        .await;
        let Ok((back, prepared)) = prepared else {
            break;
        };
        export = back;
        let Prepared {
            members,
            folders,
            mut record,
        } = match prepared {
            Ok(prepared) => prepared,
            Err(_) if receiver() == PromisedState::Hovered => {
                hovered(receiver, cx).await;
                continue;
            }
            Err(error) => {
                report(&this, origin, error.to_string(), cx);
                break;
            }
        };
        let end = if members.is_empty() {
            End::Written
        } else {
            let first = members[0].clone();
            let queued = this.update(cx, |app, cx| {
                app.queue_export(members, folders, export.staging.clone(), origin, cx)
            });
            let Ok(id) = queued else {
                break;
            };
            let end = watch(&this, &id, receiver, origin, cx).await;
            // Nothing is asked nor told before the drop, which tries again.
            if !matches!(end, End::Written) && receiver() == PromisedState::Hovered {
                hovered(receiver, cx).await;
                continue;
            }
            if let End::Locked(detail) = &end {
                // Asked as an extraction asks, the receiver waiting meanwhile.
                let (answered, answer) = futures::channel::oneshot::channel();
                let archive = super::super::archive_password::archive_of(&first.to_string_lossy());
                let asked = this.update(cx, |app, cx| {
                    app.reporting_from(origin, |app| {
                        let asked = app.ask_archive_password(
                            &archive,
                            detail,
                            move |_, _| {
                                let _ = answered.send(());
                            },
                            cx,
                        );
                        if let Some(window) = app.current_main_window() {
                            cx.defer(move |cx| {
                                let _ = window.update(cx, |_, window, _| window.activate_window());
                            });
                        }
                        asked
                    })
                });
                if asked.is_ok_and(|asked| asked) {
                    // The prompt cancelled drops its sender.
                    if answer.await.is_ok() {
                        continue;
                    }
                    cancelled(&this, origin, cx);
                    break;
                }
            }
            end
        };
        match end {
            End::Written => {
                let written = tokio::task::spawn_blocking(move || {
                    let written = export.written();
                    // Before the receiver has them: it may change them.
                    if let Err(error) = record.note() {
                        log::warn!("Cannot record what a drag wrote: {error}");
                    }
                    written
                })
                .await
                .unwrap_or_default();
                if !written.is_empty() {
                    return written;
                }
            }
            // One that took the files another way is owed nothing, and nothing to tell.
            End::Cancelled
                if matches!(receiver(), PromisedState::Taken | PromisedState::Cancelled) => {}
            End::Cancelled => cancelled(&this, origin, cx),
            End::Locked(error) | End::Failed(error) => report(&this, origin, error, cx),
        }
        break;
    }
    remove(staging).await;
    Vec::new()
}

/// Follows operation `id` to its end, with its progress and cancel in the panel.
async fn watch(
    this: &WeakEntity<OxydeApp>,
    id: &str,
    receiver: &dyn Fn() -> PromisedState,
    origin: Option<WindowId>,
    cx: &mut gpui::AsyncApp,
) -> End {
    let Ok(operations) = this.update(cx, |app, _| app.file_ops.clone()) else {
        return End::Cancelled;
    };
    let started = Instant::now();
    let mut shown = false;
    let mut previous = None;
    let end = loop {
        let tick = cx.background_executor().timer(DRAG_WATCH);
        futures::future::select(Box::pin(tick), Box::pin(operations.next_change())).await;
        let hovered = receiver() == PromisedState::Hovered;
        if !hovered && receiver() != PromisedState::Waiting {
            operations.cancel_operation(id);
        }
        let Some(progress) = operations.operation_progress(id) else {
            break End::Cancelled;
        };
        let status = progress.status.clone();
        if previous.as_ref() != Some(&progress) {
            cx.update(|cx| crate::components::operations::sync_taskbar_progress(&operations, cx));
            let _ = this.update(cx, |_, cx| cx.notify());
        }
        previous = Some(progress);
        match status {
            OpStatus::Completed => break End::Written,
            OpStatus::Cancelled => break End::Cancelled,
            OpStatus::Error(error) => {
                if operations.gave_all_but_links(id) && !hovered {
                    // The links are told; the receiver gets the rest.
                    let _ = this.update(cx, |app, cx| {
                        app.reporting_from(origin, |app| {
                            app.report_notice((Message::TransferFailed, error), None)
                        });
                        cx.notify();
                    });
                    break End::Written;
                }
                break if super::super::archive_password::password_failure(&error).is_some() {
                    End::Locked(error)
                } else {
                    End::Failed(error)
                };
            }
            OpStatus::Queued | OpStatus::Calculating | OpStatus::Running | OpStatus::Paused => {
                if !shown && !hovered && started.elapsed() >= PROGRESS_DELAY {
                    shown = true;
                    if let Some(app) = this.upgrade() {
                        let id = id.to_owned();
                        cx.update(|cx| {
                            crate::components::operations::open_operations_window(app, Some(id), cx)
                        });
                    }
                }
            }
        }
    };
    let _ = this.update(cx, |app, cx| {
        app.operation_windows.remove(id);
        cx.notify();
    });
    cx.update(|cx| crate::components::operations::sync_taskbar_progress(&operations, cx));
    end
}

fn cancelled(this: &WeakEntity<OxydeApp>, origin: Option<WindowId>, cx: &mut gpui::AsyncApp) {
    let _ = this.update(cx, |app, cx| {
        app.reporting_from(origin, |app| {
            app.toast(
                ToastKind::Info,
                Message::DragExportCancelled,
                String::new(),
                0,
                cx,
            )
        });
        cx.notify();
    });
}

fn report(
    this: &WeakEntity<OxydeApp>,
    origin: Option<WindowId>,
    error: String,
    cx: &mut gpui::AsyncApp,
) {
    log::warn!("Files dragged out of an archive were not written: {error}");
    let _ = this.update(cx, |app, cx| {
        app.reporting_from(origin, |app| {
            app.report_notice((Message::DragExportFailed, error), None)
        });
        cx.notify();
    });
}

#[cfg(test)]
#[path = "tests/export.rs"]
mod tests;
