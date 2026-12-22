mod assets;
mod pixels;
mod presentation;
pub(crate) use presentation::{frame, DETAIL_SIZE, TITLE_SIZE};
pub(crate) mod hover;
mod image_cache;
mod native;
mod pdf_cache;
mod placement;
mod preview;
mod video;
mod viewer;
pub(crate) use native::NativeTooltipExt;
mod position;

/// Image and PDF caches respectively; each total overlaps the preview budget.
pub(crate) fn diagnostic_cache_snapshot() -> [Option<(usize, usize)>; 2] {
    [
        image_cache::diagnostic_snapshot(),
        pdf_cache::diagnostic_snapshot(),
    ]
}

use crate::ui::components::icons::{get_preview_type, PreviewType};
use crate::ui::format::format_date;
use crate::ui::i18n::{FluentArgs, I18nContext, Message};
use gpui::*;
use std::sync::Arc;
use video::CancelVideoPreview;

/// Forgets `path`'s previews, GPUI's loaded assets included: the next tooltip reads it again.
pub(crate) fn invalidate_media_preview(path: &str, cx: &mut App) {
    crate::ui::audio_covers::invalidate(path);
    pdf_cache::invalidate(path);
    image_cache::invalidate(std::path::Path::new(path));
    cx.remove_asset::<assets::TooltipImageAsset>(&std::path::PathBuf::from(path));
    cx.remove_asset::<assets::TooltipPreviewAsset>(&SharedString::from(path.to_owned()));
}

// Worker-only lookup: signature checks must stay outside UI rendering.
pub(crate) fn cached_media_pixels(path: &str, pdf: bool) -> Option<Arc<RenderImage>> {
    if pdf {
        pdf_cache::cached(path)
    } else {
        image_cache::cached(std::path::Path::new(path)).map(|preview| preview.image)
    }
}

/// Un composant de bulle d'aide (Tooltip) dans le style Oxyde.
pub struct Tooltip {
    native_presentation: bool,
    title: SharedString,
    wrap_title: bool,
    meta: Option<SharedString>,
    shortcut: Option<SharedString>,
    secondary_action: Option<(SharedString, SharedString)>,
    file_info: Option<FileInfo>,
    preview_view: Option<Entity<PreviewTask>>,
    fixed_bounds: Option<std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>>,
}

struct FileInfo {
    type_label: String,
    /// Complete location line; wrapped after path separators.
    location: Option<SharedString>,
    /// Context lines after the location, such as the deletion date.
    extra: Vec<SharedString>,
    notice: Vec<SharedString>,
    network: Option<oxyde_platform_api::models::FileEntry>,
    size: (u64, bool, bool),
    /// Unix permission bits, shown above the modification date.
    mode: Option<u32>,
    date: u64,
}

#[derive(Clone)]
enum PreviewData {
    Image(Arc<RenderImage>),
    /// Shared: the task is copied at each state check and the text at each render.
    Text(SharedString),
}

type PreviewPixels = (Arc<RenderImage>, Option<(u32, u32)>);

impl Tooltip {
    pub(super) fn ready_for_initial_display(&self, cx: &mut App) -> bool {
        self.preview_view
            .as_ref()
            .map(|preview| preview.read(cx).clone())
            .is_none_or(|preview| preview.ready_for_initial_display(cx))
    }

    pub(super) fn cached_for_handover(&self, cx: &mut App) -> bool {
        self.preview_view
            .as_ref()
            .map(|preview| preview.read(cx).clone())
            .is_some_and(|preview| preview.cached_for_handover(cx))
    }

    pub(super) fn ready_for_handover(&self, cx: &mut App) -> bool {
        self.preview_view
            .as_ref()
            .map(|preview| preview.read(cx).clone())
            .is_none_or(|preview| preview.ready_for_handover(cx))
    }
    pub(crate) fn fixed_path(
        title: SharedString,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            cx.new(|_| Self {
                native_presentation: false,
                secondary_action: None,
                title: title.clone(),
                wrap_title: true,
                meta: None,
                shortcut: None,
                file_info: None,
                preview_view: None,
                fixed_bounds: Some(bounds.clone()),
            })
            .into()
        }
    }
    /// Place any plain tooltip below its source element instead of the pointer.
    pub(crate) fn anchored(
        builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| {
            let view = builder(window, cx);
            if let Ok(tooltip) = view.clone().downcast::<Self>() {
                tooltip.update(cx, |tooltip, _| tooltip.fixed_bounds = Some(bounds.clone()));
            }
            view
        }
    }
    pub fn for_drive(
        name: String,
        drive: oxyde_platform_api::models::DriveInfo,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            cx.new(|_| DriveTooltip {
                name: name.clone().into(),
                drive: drive.clone(),
            })
            .into()
        }
    }
    pub fn for_delete(
        handle: Entity<crate::ui::app::OxydeApp>,
        pane_id: String,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| {
            let permanent =
                window.modifiers().shift || handle.read(cx).pane_delete_is_permanent(&pane_id);
            let title = cx.i18n().text(if permanent {
                Message::TrashDeletePermanent
            } else {
                Message::Delete
            });
            let pane_id = pane_id.clone();
            cx.new(|cx| {
                cx.observe(&handle, move |tooltip: &mut Self, app, cx| {
                    let app = app.read(cx);
                    let permanent = app.shift_delete || app.pane_delete_is_permanent(&pane_id);
                    tooltip.title = cx.i18n().text(if permanent {
                        Message::TrashDeletePermanent
                    } else {
                        Message::Delete
                    });
                    tooltip.shortcut = Some(delete_label(app.shift_delete, cx.i18n()).into());
                    cx.notify();
                })
                .detach();
                Self {
                    native_presentation: false,
                    secondary_action: None,
                    title,
                    wrap_title: false,
                    meta: None,
                    shortcut: Some(delete_label(window.modifiers().shift, cx.i18n()).into()),
                    file_info: None,
                    fixed_bounds: None,
                    preview_view: None,
                }
            })
            .into()
        }
    }
    /// What a pane item's tooltip shows that can change while it is hovered.
    pub(crate) fn item_revision(
        file: &oxyde_platform_api::models::FileEntry,
        provisional_size: bool,
    ) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (
            file.size,
            file.modified,
            file.is_calculated,
            file.cloud_status,
            provisional_size,
        )
            .hash(&mut hasher);
        hasher.finish()
    }

    /// The single entry point for pane items, in list and grid views alike.
    /// Order: name, type, size, modification date, location, context lines.
    pub(crate) fn for_item(
        file: oxyde_platform_api::models::FileEntry,
        search_result: bool,
        previews: bool,
        provisional_size: bool,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            if file.original_path.is_none()
                && crate::ui::components::file_list::network_entry(&file)
            {
                return cx
                    .new(|_| Self {
                        native_presentation: false,
                        secondary_action: None,
                        title: file.name.clone().into(),
                        wrap_title: false,
                        meta: None,
                        shortcut: None,
                        file_info: Some(FileInfo {
                            type_label: String::new(),
                            location: None,
                            extra: Vec::new(),
                            notice: Vec::new(),
                            network: Some(file.clone()),
                            size: (0, false, false),
                            mode: None,
                            date: 0,
                        }),
                        fixed_bounds: None,
                        preview_view: None,
                    })
                    .into();
            }
            let parent = |path: &str| {
                std::path::Path::new(path)
                    .parent()
                    .map(|parent| parent.to_string_lossy().into_owned())
            };
            let line = |message: Message, value: String| {
                let mut args = FluentArgs::new();
                args.set("value", value);
                cx.i18n().text_with_args(message, &args)
            };
            let (location, mut extra) = if let Some(original) = &file.original_path {
                let deleted = file.deleted_time.and_then(|date| u64::try_from(date).ok());
                (
                    Some(line(
                        Message::TooltipOriginalLocation,
                        parent(original).unwrap_or_default(),
                    )),
                    deleted
                        .map(|deleted| {
                            line(
                                Message::TooltipDeleted,
                                format_date(deleted, crate::ui::format::date_format(cx)),
                            )
                        })
                        .into_iter()
                        .collect(),
                )
            } else if search_result {
                (
                    parent(&file.path).map(|parent| line(Message::TooltipLocation, parent)),
                    Vec::new(),
                )
            } else {
                (None, Vec::new())
            };
            if let Some(status) = file.cloud_status {
                extra.push(
                    cx.i18n()
                        .text(crate::ui::components::file_list::cloud_status_message(
                            status,
                        )),
                );
            }
            let notice = if provisional_size {
                cx.i18n()
                    .text(Message::FolderSizeProvisionalDescription)
                    .lines()
                    .map(|line| SharedString::from(line.to_owned()))
                    .collect()
            } else {
                Vec::new()
            };
            let info = FileInfo {
                type_label: crate::ui::components::file_list::file_type_display(&file, cx.i18n()),
                location,
                extra,
                notice,
                network: None,
                size: (file.size, file.is_dir, file.is_calculated),
                mode: file.mode,
                date: file.modified,
            };
            // Files inside archives have no preview, as in the Viewer: their path is not on disk.
            // A file left in the cloud has none either: reading it would download it. A folder
            // has none whatever its name: `d` or `photos.jpg` is no D source or image.
            let previews = previews
                && !file.is_dir
                && file.archive_path.is_none()
                && !file.is_cloud_placeholder;
            Self::new_for_file(
                crate::ui::format::entry_name(&file, cx.i18n()),
                file.path.clone(),
                info,
                previews,
                cx,
            )
            .into()
        }
    }
    /// Keep action labels and their optional keyboard shortcut on one line.
    pub fn with_shortcut(
        title: impl Into<SharedString>,
        shortcut: Option<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::label_tooltip(title.into(), shortcut, None)
    }
    /// An alternate mouse action below the primary label, with its own shortcut.
    pub fn with_secondary_action(
        title: SharedString,
        label: SharedString,
        shortcut: SharedString,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::with_shortcut_and_secondary_action(title, None, label, shortcut)
    }

    /// The same, the primary label keeping its own shortcut beside it.
    pub fn with_shortcut_and_secondary_action(
        title: SharedString,
        title_shortcut: Option<SharedString>,
        label: SharedString,
        shortcut: SharedString,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            cx.new(|_| Self {
                native_presentation: false,
                title: title.clone(),
                wrap_title: false,
                meta: None,
                shortcut: title_shortcut.clone(),
                secondary_action: Some((label.clone(), shortcut.clone())),
                file_info: None,
                preview_view: None,
                fixed_bounds: None,
            })
            .into()
        }
    }

    /// A label, wrapped past the reading measure rather than cut.
    pub fn text(
        title: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::plain_text(title.into())
    }

    fn plain_text(title: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            cx.new(|_| Self {
                native_presentation: false,
                secondary_action: None,
                title: title.clone(),
                wrap_title: true,
                meta: None,
                shortcut: None,
                file_info: None,
                fixed_bounds: None,
                preview_view: None,
            })
            .into()
        }
    }

    /// Show details below the title.
    pub fn with_meta(
        title: impl Into<SharedString>,
        meta: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::label_tooltip(title.into(), None, Some(meta.into()))
    }

    /// Show the shortcut beside the title and the details below.
    pub(super) fn with_shortcut_and_meta(
        title: impl Into<SharedString>,
        shortcut: impl Into<SharedString>,
        meta: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::label_tooltip(title.into(), Some(shortcut.into()), Some(meta.into()))
    }

    fn label_tooltip(
        title: SharedString,
        shortcut: Option<SharedString>,
        meta: Option<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            cx.new(|_| Self {
                native_presentation: false,
                secondary_action: None,
                title: title.clone(),
                wrap_title: false,
                meta: meta.clone(),
                shortcut: shortcut.clone(),
                file_info: None,
                fixed_bounds: None,
                preview_view: None,
            })
            .into()
        }
    }

    pub fn duplicate_result(name: String, location: String, cx: &mut App) -> AnyView {
        cx.new(|_| DuplicateResultTooltip {
            name: name.into(),
            location,
        })
        .into()
    }

    fn new_for_file(
        name: String,
        path: String,
        info: FileInfo,
        previews: bool,
        cx: &mut App,
    ) -> Entity<Self> {
        let preview_type = get_preview_type(&name);
        cx.new(|cx| {
            let preview_view = if previews && preview_type != PreviewType::None {
                Some(cx.new(|cx| PreviewTask::new(path, preview_type, cx)))
            } else {
                None
            };
            if let Some(preview) = &preview_view {
                cx.observe(preview, |_, _, cx| cx.notify()).detach();
            }

            Self {
                native_presentation: false,
                secondary_action: None,
                title: SharedString::from(name),
                wrap_title: false,
                meta: None,
                shortcut: None,
                file_info: Some(info),
                fixed_bounds: None,
                preview_view,
            }
        })
    }
}

struct DriveTooltip {
    name: SharedString,
    drive: oxyde_platform_api::models::DriveInfo,
}

struct DuplicateResultTooltip {
    name: SharedString,
    location: String,
}

#[derive(Clone)]
pub struct PreviewTask {
    viewer: bool,
    transition_image: Option<PreviewPixels>,
    maximum_size: Option<Size<Pixels>>,
    data: Option<PreviewData>,
    media_asset: Option<SharedString>,
    original_image: Option<std::path::PathBuf>,
    audio_source: Option<String>,
    audio_cached: bool,
    message: Option<Message>,
    loading_delay_elapsed: bool,
    _video_cancellation: Option<Arc<CancelVideoPreview>>,
    _load_task: Option<Arc<Task<()>>>,
}

/// Delete's keys, with Shift while it is held.
fn delete_label(shift: bool, i18n: &crate::ui::i18n::I18n) -> String {
    use crate::ui::shortcuts::Command;
    if shift {
        Command::DeletePermanently
    } else {
        Command::Delete
    }
    .label(i18n)
}
