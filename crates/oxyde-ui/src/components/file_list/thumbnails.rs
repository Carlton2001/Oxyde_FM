use crate::components::icons::render_file_icon;
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
mod lifecycle;
pub(crate) use lifecycle::clear_grid_thumbnails;
use lifecycle::Source;

pub(super) fn is_audio(file: &oxyde_platform_api::models::FileEntry) -> bool {
    file.native_kind == Some(oxyde_platform_api::models::file_entry::NativeFileKind::Audio)
        || file.name.rsplit_once('.').is_some_and(|(_, extension)| {
            crate::components::icons::AUDIO_EXTENSIONS
                .contains(extension.to_ascii_lowercase().as_str())
        })
}

/// Files inside archives have none: their path is not on disk. Nor do files left in the
/// cloud: reading them would download them. A phone gives its own.
pub(crate) fn supports_thumbnail(file: &oxyde_platform_api::models::FileEntry) -> bool {
    if crate::portable_previews::on_device(&file.path) {
        return crate::portable_previews::has_thumbnail(file);
    }
    file.archive_path.is_none()
        && !file.is_cloud_placeholder
        && (is_audio(file)
            || matches!(
                crate::components::icons::get_preview_type(&file.name),
                crate::components::icons::PreviewType::Image
                    | crate::components::icons::PreviewType::Pdf
                    | crate::components::icons::PreviewType::Video
            ))
}

struct GridThumbnailAsset;
impl Asset for GridThumbnailAsset {
    type Source = Source;
    type Output = Result<std::sync::Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        let device = crate::portable_previews::on_device(&source.path).then(|| {
            let awaited = crate::portable_previews::Awaited::default();
            let cancel = awaited.cancel();
            let (source, renderer) = (source.clone(), renderer.clone());
            let task = crate::preview_jobs::load_portable(move || {
                crate::preview_disk::load_device_grid(
                    &source.path,
                    source.size,
                    source.modified,
                    cancel,
                    &renderer,
                )
            });
            (awaited, task)
        });
        let (path, stamp, audio) = (source.path.clone(), source.stamp.clone(), source.audio);
        let cached = crate::preview_jobs::load_cached(move || {
            crate::preview_disk::cached_grid(&path, stamp.as_ref())
        });
        let task = crate::preview_jobs::load(move || {
            crate::preview_disk::load_grid(
                &source.path,
                source.stamp.as_ref(),
                source.audio,
                &renderer,
            )
            .map_err(|error| ImageCacheError::Asset(error.into()))
        });
        async move {
            if let Some((_awaited, task)) = device {
                return task
                    .await
                    .map_err(|error| ImageCacheError::Asset(error.into()));
            }
            if !audio {
                if let Ok(image) = cached.await {
                    return Ok(image);
                }
            }
            let image = task
                .await
                .map_err(|error| ImageCacheError::Asset(error.into()))?;
            Ok(image)
        }
    }
}

/// The thumbnail fills its card's area (`CardSpec::thumbnail_*`) at its proportions;
/// until it loads, or without one, the card's icon shows at `CardSpec::icon`.
pub(crate) fn render_grid_thumbnail(
    file: &oxyde_platform_api::models::FileEntry,
    pane_id: &str,
    fallback_icon: crate::components::icons::IconType,
    theme: OxydeTheme,
    system: bool,
    spec: crate::style::CardSpec,
) -> impl IntoElement {
    let path = file.path.clone();
    let fallback_path = path.clone();
    let source = Source::for_file(file);
    let owner: SharedString = format!("grid-thumbnail-owner-{pane_id}-{path}").into();
    img(move |window: &mut Window, cx: &mut App| lifecycle::thumbnail(&source, &owner, window, cx))
        .id(SharedString::from(format!("grid-thumbnail-{path}")))
        .w(spec.thumbnail_width)
        .h(spec.thumbnail_height)
        .object_fit(ObjectFit::Contain)
        // The fallback is laid out inside the thumbnail's box, which is wider than the icon.
        .with_fallback(move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(render_file_icon(
                    fallback_path.clone(),
                    fallback_icon,
                    spec.icon,
                    &theme,
                    system,
                    true,
                ))
                .into_any_element()
        })
}

#[cfg(test)]
#[path = "thumbnails/tests/audio.rs"]
mod audio_tests;
