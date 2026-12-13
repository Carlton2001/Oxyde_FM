//! The New submenu of a folder's background: New folder and Empty file, created by
//! Oxyde, then the Windows Shell's own New submenu, or the user's templates folder
//! on Linux, as Nautilus lists it under New Document.

use super::context_menus::{NativeMenuLoad, NATIVE_MENU_TIMEOUT};
use super::{ContextMenuContent, ContextMenuInstance, OxydeApp};
use crate::ui::components::dropdown::{DropdownItem, IconName};
#[cfg(target_os = "windows")]
use crate::ui::components::icons::get_icon_type;
use crate::ui::components::icons::IconType;
use crate::ui::i18n::{I18n, I18nContext, Message};
use gpui::*;
#[cfg(target_os = "windows")]
use oxyde_lib::platform::{platform, ShellNewCommand, ShellNewTemplate};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The Shell is asked again after a minute. The templates folder is read again at
/// each opening, as Nautilus follows its changes.
#[cfg(target_os = "windows")]
const CATALOG_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
#[cfg(not(target_os = "windows"))]
const CATALOG_REFRESH_INTERVAL: Duration = Duration::ZERO;

#[derive(Default)]
pub(super) struct Catalog {
    request: Option<(Source, Instant)>,
    /// Kept from one folder to the next while the new folder's list loads: the
    /// New menu hardly depends on the folder, and the open submenu must not grow
    /// under the pointer.
    rows: Vec<Row>,
    /// Whether `rows` carry Windows icons.
    rows_icons: bool,
    load: Option<Task<()>>,
    /// The New submenu open while a load runs, refreshed when it ends.
    pending_menu: Option<(UniformListScrollHandle, Target)>,
}

#[derive(Clone, PartialEq, Eq)]
struct Source {
    folder: String,
    icons: bool,
    /// Hidden templates are listed while hidden files are shown (Linux).
    hidden: bool,
}

#[derive(Clone)]
enum Action {
    #[cfg(target_os = "windows")]
    Shell {
        command: ShellNewCommand,
        /// Rename the created item, unless Windows hands it to a program.
        rename: bool,
    },
    #[cfg(target_os = "windows")]
    Template(Arc<ShellNewTemplate>),
    /// A template, copied into the folder as `name`.
    #[cfg(not(target_os = "windows"))]
    Document { path: Arc<Path>, name: Arc<str> },
    /// A subfolder of the templates folder, shown as a submenu.
    #[cfg(not(target_os = "windows"))]
    Folder(Arc<[Row]>),
    #[cfg(not(target_os = "windows"))]
    Separator,
    /// Opens the templates folder, created if missing.
    #[cfg(not(target_os = "windows"))]
    OpenFolder(Arc<Path>),
}

struct Row {
    label: String,
    icon: IconName,
    action: Action,
}

#[cfg(target_os = "windows")]
fn file_icon(extension: Option<&str>, system: bool) -> IconName {
    let Some(extension) = extension else {
        return IconName::FileType {
            path: "oxyde_file_generic".into(),
            icon: IconType::File,
            system,
        };
    };
    let extension = extension.trim_start_matches('.');
    let icon = get_icon_type(&format!("file.{extension}"), false, None, false, false);
    IconName::FileType {
        path: format!("oxyde_ext_{extension}"),
        icon,
        system,
    }
}

#[cfg(target_os = "windows")]
fn load_rows(source: &Source) -> Vec<Row> {
    let entries = platform().shell_new_menu(&source.folder, source.icons);
    match entries {
        Ok(entries) if !entries.is_empty() => entries
            .into_iter()
            .map(|entry| {
                let label = entry.command.label.clone();
                let icon = if let Some(bitmap) = entry.icon {
                    IconName::ShellIcon(Arc::new(RenderImage::new(vec![image::Frame::new(bitmap)])))
                } else {
                    file_icon(entry.extension.as_deref(), source.icons)
                };
                Row {
                    label,
                    icon,
                    action: Action::Shell {
                        command: entry.command,
                        rename: !entry.runs_program,
                    },
                }
            })
            .collect(),
        other => {
            if let Err(error) = other {
                log::warn!("Cannot read the Windows New submenu: {error}");
            }
            template_rows(source.icons)
        }
    }
}

/// The registrations Oxyde can create itself, when the Shell's submenu is unavailable.
#[cfg(target_os = "windows")]
fn template_rows(icons: bool) -> Vec<Row> {
    platform()
        .shell_new_templates()
        .unwrap_or_default()
        .into_iter()
        .map(|template| Row {
            label: template.label.clone(),
            icon: file_icon(Some(&template.extension), icons),
            action: Action::Template(Arc::new(template)),
        })
        .collect()
}

#[cfg(not(target_os = "windows"))]
mod templates;
#[cfg(not(target_os = "windows"))]
use templates::load_rows;

/// What stands in for a list that failed or hangs.
fn fallback_rows(icons: bool) -> Vec<Row> {
    #[cfg(target_os = "windows")]
    return template_rows(icons);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = icons;
        Vec::new()
    }
}

fn same_rows(left: &[Row], right: &[Row]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.label == right.label
                && match (&left.action, &right.action) {
                    #[cfg(not(target_os = "windows"))]
                    (
                        Action::Document { path, name },
                        Action::Document {
                            path: other_path,
                            name: other_name,
                        },
                    ) => path == other_path && name == other_name,
                    #[cfg(not(target_os = "windows"))]
                    (Action::Folder(left), Action::Folder(right)) => same_rows(left, right),
                    #[cfg(not(target_os = "windows"))]
                    (Action::Separator, Action::Separator) => true,
                    #[cfg(not(target_os = "windows"))]
                    (Action::OpenFolder(left), Action::OpenFolder(right)) => left == right,
                    #[cfg(not(target_os = "windows"))]
                    _ => false,
                    #[cfg(target_os = "windows")]
                    _ => true,
                }
        })
}

#[derive(Clone)]
struct Target {
    pane_id: String,
    tab_id: String,
    path: String,
}

impl Target {
    fn still_writable(&self, app: &OxydeApp) -> bool {
        app.state.find_pane(&self.pane_id).is_some_and(|pane| {
            let tab = pane.active_tab();
            tab.id == self.tab_id
                && tab.path == self.path
                && tab.archive_root.is_none()
                && !app.is_read_only_location(&self.pane_id, &self.path)
        })
    }
}

impl OxydeApp {
    pub(crate) fn new_menu_item(
        &self,
        handle: Entity<Self>,
        pane_id: &str,
        i18n: &I18n,
    ) -> Option<DropdownItem> {
        let tab = self.state.find_pane(pane_id)?.active_tab();
        if tab.archive_root.is_some() || !Path::new(&tab.path).is_absolute() {
            return None;
        }
        let target = Target {
            pane_id: pane_id.to_owned(),
            tab_id: tab.id.clone(),
            path: tab.path.clone(),
        };
        let (click_handle, click_target) = (handle.clone(), target.clone());
        Some(
            // A click opens the submenu again once the keyboard has closed it.
            DropdownItem::new(i18n.text(Message::NewItem).to_string(), move |_, app| {
                click_handle.update(app, |this, cx| {
                    if let [root] = this.context_menus.as_slice() {
                        let (position, open_left) = (root.position, root.open_left);
                        this.open_new_menu(click_target.clone(), position, open_left, cx);
                    }
                });
            })
            .icon(IconName::CirclePlus)
            .stay_open(true)
            .has_submenu(true)
            .on_hover(move |position, open_left, app| {
                handle.update(app, |this, cx| {
                    this.open_new_menu(target.clone(), position, open_left, cx)
                });
            }),
        )
    }

    pub(super) fn refresh_new_menu_catalog(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane(&self.state.active_pane_id) {
            let tab = pane.active_tab();
            if tab.archive_root.is_none() && Path::new(&tab.path).is_absolute() {
                self.request_new_menu_catalog(tab.path.clone(), cx);
            }
        }
    }

    fn request_new_menu_catalog(&mut self, folder: String, cx: &mut Context<Self>) {
        let source = Source {
            folder,
            icons: cfg!(target_os = "windows") && self.use_system_icons(),
            hidden: self.show_hidden,
        };
        let catalog = &mut self.new_menu_catalog;
        let same_source = catalog
            .request
            .as_ref()
            .is_some_and(|(key, _)| key == &source);
        if same_source
            && (catalog.load.is_some()
                || catalog
                    .request
                    .as_ref()
                    .is_some_and(|(_, time)| time.elapsed() < CATALOG_REFRESH_INTERVAL))
        {
            return;
        }
        if !same_source {
            catalog.load = None;
            catalog.pending_menu = None;
            catalog.request = None;
            if catalog.rows_icons != source.icons {
                catalog.rows.clear();
            }
        }
        let Some(load) = NativeMenuLoad::start() else {
            return;
        };
        catalog.request = Some((source.clone(), Instant::now()));
        let icons = source.icons;
        let timer = cx.background_executor().timer(NATIVE_MENU_TIMEOUT);
        catalog.load = Some(cx.spawn(async move |this, cx| {
            let worker = tokio::task::spawn_blocking(move || {
                let _load = load;
                load_rows(&source)
            });
            let loaded = match futures::future::select(worker, timer).await {
                futures::future::Either::Left((Ok(rows), _)) => Some(rows),
                futures::future::Either::Left((Err(error), _)) => {
                    log::warn!("New menu task failed: {error}");
                    None
                }
                futures::future::Either::Right(_) => {
                    log::warn!("New menu load timed out");
                    None
                }
            };
            let failed = loaded.is_none();
            // The registry's list stands in for a Shell that failed or hangs.
            let rows = match loaded {
                Some(rows) => rows,
                None => tokio::task::spawn_blocking(move || fallback_rows(icons))
                    .await
                    .unwrap_or_default(),
            };
            let _ = this.update(cx, |this, cx| {
                let catalog = &mut this.new_menu_catalog;
                catalog.load = None;
                if failed {
                    // Ask the Shell again at the next opening rather than in a minute.
                    catalog.request = None;
                }
                let kept = catalog.rows_icons == icons && !catalog.rows.is_empty();
                // A failure keeps the Shell's last list rather than the registry's.
                let changed = if failed && kept {
                    false
                } else {
                    let previous = std::mem::replace(&mut catalog.rows, rows);
                    catalog.rows_icons = icons;
                    !kept || !same_rows(&previous, &catalog.rows)
                };
                if let Some((scroll, target)) = catalog.pending_menu.take() {
                    // A submenu, or a menu of its own under the actions bar.
                    let index = this
                        .context_menus
                        .iter()
                        .take(2)
                        .position(|menu| Rc::ptr_eq(&menu.scroll_handle.0, &scroll.0));
                    if let Some(index) = index.filter(|_| changed && target.still_writable(this)) {
                        // A folder's submenu may list templates that are gone.
                        this.context_menus.truncate(index + 1);
                        this.context_menus[index].content =
                            ContextMenuContent::Items(this.new_menu_items(&target, cx));
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn open_new_menu(
        &mut self,
        target: Target,
        position: Point<Pixels>,
        open_left: bool,
        cx: &mut Context<Self>,
    ) {
        if self.context_menus.is_empty() {
            return;
        }
        self.show_new_menu(1, target, position, open_left, cx);
    }

    /// The New menu on its own, under the actions bar's button of `pane_id`.
    pub(crate) fn open_new_dropdown(
        &mut self,
        pane_id: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.state.find_pane(pane_id).map(|pane| pane.active_tab()) else {
            return;
        };
        let target = Target {
            pane_id: pane_id.to_owned(),
            tab_id: tab.id.clone(),
            path: tab.path.clone(),
        };
        self.context_menus.clear();
        self.show_new_menu(0, target, position, false, cx);
    }

    fn show_new_menu(
        &mut self,
        depth: usize,
        target: Target,
        position: Point<Pixels>,
        open_left: bool,
        cx: &mut Context<Self>,
    ) {
        if !target.still_writable(self) {
            return;
        }
        self.request_new_menu_catalog(target.path.clone(), cx);
        let scroll_handle = UniformListScrollHandle::new();
        let catalog = &mut self.new_menu_catalog;
        if catalog.load.is_some() {
            catalog.pending_menu = Some((scroll_handle.clone(), target.clone()));
        }
        let items = self.new_menu_items(&target, cx);
        self.push_new_submenu(depth, items, scroll_handle, position, open_left, cx);
    }

    fn push_new_submenu(
        &mut self,
        depth: usize,
        items: Vec<DropdownItem>,
        scroll_handle: UniformListScrollHandle,
        position: Point<Pixels>,
        open_left: bool,
        cx: &mut Context<Self>,
    ) {
        self.context_menus.truncate(depth);
        self.context_menus.push(ContextMenuInstance {
            shortcuts: self.context_menus.last().is_some_and(|menu| menu.shortcuts),
            native_bounds: None,
            position,
            content: ContextMenuContent::Items(items),
            scroll_handle,
            width: px(0.0),
            open_left,
            open_up: false,
            hovered_item: None,
            native_request_id: None,
        });
        cx.notify();
    }

    /// Shows the templates folder in the pane, after creating it if `user-dirs.dirs`
    /// names a folder that does not exist yet.
    #[cfg(not(target_os = "windows"))]
    fn open_templates_folder(
        &mut self,
        pane_id: String,
        folder: Arc<Path>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let path = folder.clone();
            let created = tokio::task::spawn_blocking(move || std::fs::create_dir_all(&path)).await;
            let _ = this.update(cx, |this, cx| {
                let error = match created {
                    Ok(Ok(())) => {
                        this.navigate_to(&pane_id, folder.to_string_lossy().into_owned(), cx);
                        return;
                    }
                    Ok(Err(error)) => error.to_string(),
                    Err(error) => error.to_string(),
                };
                this.toast(super::ToastKind::Error, Message::ToastFailed, error, 0, cx);
            });
        })
        .detach();
    }

    /// A subfolder of the templates folder, opened as menu `depth`.
    #[cfg(not(target_os = "windows"))]
    fn open_template_folder(
        &mut self,
        rows: &[Row],
        target: &Target,
        depth: usize,
        position: Point<Pixels>,
        open_left: bool,
        cx: &mut Context<Self>,
    ) {
        if self.context_menus.len() < depth || !target.still_writable(self) {
            return;
        }
        let items = self.row_items(rows, target, depth, cx);
        self.push_new_submenu(
            depth,
            items,
            UniformListScrollHandle::new(),
            position,
            open_left,
            cx,
        );
    }

    fn new_menu_items(&self, target: &Target, cx: &Context<Self>) -> Vec<DropdownItem> {
        let app = cx.entity();
        let i18n = cx.i18n();
        let system = cfg!(target_os = "windows") && self.use_system_icons();
        let mut items = Vec::with_capacity(3 + self.new_menu_catalog.rows.len());
        for (label, folder, icon) in [
            (
                Message::NewFolder,
                true,
                IconName::FileType {
                    path: String::new(),
                    icon: IconType::Folder,
                    system,
                },
            ),
            (
                Message::NewEmptyFile,
                false,
                if system {
                    IconName::FileType {
                        path: "oxyde_file_generic".into(),
                        icon: IconType::File,
                        system,
                    }
                } else {
                    IconName::FilePlus
                },
            ),
        ] {
            let (app, target) = (app.clone(), target.clone());
            items.push(
                DropdownItem::new(i18n.text(label).to_string(), move |_, cx| {
                    app.update(cx, |this, cx| {
                        if target.still_writable(this) {
                            if folder {
                                this.create_new_folder(&target.pane_id, cx);
                            } else {
                                this.create_new_file(&target.pane_id, cx);
                            }
                        }
                    });
                })
                .icon(icon),
            );
        }
        if !self.new_menu_catalog.rows.is_empty() {
            items.push(DropdownItem::separator());
        }
        items.extend(self.row_items(&self.new_menu_catalog.rows, target, 1, cx));
        items
    }

    /// The items of `rows`, shown in menu `depth`.
    fn row_items(
        &self,
        rows: &[Row],
        target: &Target,
        depth: usize,
        cx: &Context<Self>,
    ) -> Vec<DropdownItem> {
        // Only the templates folder has submenus of its own.
        let _ = depth;
        let app = cx.entity();
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            #[cfg(not(target_os = "windows"))]
            if let Action::Separator = &row.action {
                items.push(DropdownItem::separator());
                continue;
            }
            #[cfg(not(target_os = "windows"))]
            if let Action::OpenFolder(folder) = &row.action {
                let (app, pane_id, folder) = (app.clone(), target.pane_id.clone(), folder.clone());
                items.push(
                    DropdownItem::new(
                        cx.i18n().text(Message::OpenTemplatesFolder).to_string(),
                        move |_, cx| {
                            app.update(cx, |this, cx| {
                                this.open_templates_folder(pane_id.clone(), folder.clone(), cx)
                            });
                        },
                    )
                    .icon(row.icon.clone()),
                );
                continue;
            }
            #[cfg(not(target_os = "windows"))]
            if let Action::Folder(children) = &row.action {
                let (click_app, click_target, click_rows) =
                    (app.clone(), target.clone(), children.clone());
                let (app, target, children) = (app.clone(), target.clone(), children.clone());
                items.push(
                    // A click opens the submenu again once the keyboard has closed it.
                    DropdownItem::new(row.label.clone(), move |_, cx| {
                        click_app.update(cx, |this, cx| {
                            if this.context_menus.len() == depth + 1 {
                                let (position, open_left) = (
                                    this.context_menus[depth].position,
                                    this.context_menus[depth].open_left,
                                );
                                this.open_template_folder(
                                    &click_rows,
                                    &click_target,
                                    depth + 1,
                                    position,
                                    open_left,
                                    cx,
                                );
                            }
                        });
                    })
                    .icon(row.icon.clone())
                    .stay_open(true)
                    .has_submenu(true)
                    .on_hover(move |position, open_left, cx| {
                        app.update(cx, |this, cx| {
                            this.open_template_folder(
                                &children,
                                &target,
                                depth + 1,
                                position,
                                open_left,
                                cx,
                            )
                        });
                    }),
                );
                continue;
            }
            let (app, target, action) = (app.clone(), target.clone(), row.action.clone());
            items.push(
                DropdownItem::new(row.label.clone(), move |_, cx| {
                    app.update(cx, |this, cx| {
                        if target.still_writable(this) {
                            match action.clone() {
                                #[cfg(target_os = "windows")]
                                Action::Shell { command, rename } => this.run_native_menu_action(
                                    vec![target.path.clone()],
                                    rename.then(|| target.tab_id.clone()),
                                    true,
                                    move |path| {
                                        platform().execute_shell_new_command(&path[0], &command)
                                    },
                                    cx,
                                ),
                                #[cfg(target_os = "windows")]
                                Action::Template(template) => {
                                    this.create_new_template(&target.pane_id, template, cx)
                                }
                                #[cfg(not(target_os = "windows"))]
                                Action::Document { path, name } => {
                                    this.create_new_document(&target.pane_id, path, name, cx)
                                }
                                #[cfg(not(target_os = "windows"))]
                                Action::Folder(_) | Action::Separator | Action::OpenFolder(_) => {}
                            }
                        }
                    });
                })
                .icon(row.icon.clone()),
            );
        }
        items
    }
}
