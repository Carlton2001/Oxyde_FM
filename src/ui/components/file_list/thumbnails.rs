use crate::ui::components::icons::render_file_icon;
use crate::ui::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
mod lifecycle;
pub(crate) use lifecycle::clear_grid_thumbnails;
use lifecycle::Source;

pub(super) fn is_audio(file: &oxyde_lib::models::FileEntry) -> bool {
    file.native_kind == Some(oxyde_lib::models::file_entry::NativeFileKind::Audio)
        || file.name.rsplit_once('.').is_some_and(|(_, extension)| {
            crate::ui::components::icons::AUDIO_EXTENSIONS
                .contains(extension.to_ascii_lowercase().as_str())
        })
}

/// Files inside archives have none: their path is not on disk. Nor do files left in the
/// cloud: reading them would download them.
pub(crate) fn supports_thumbnail(file: &oxyde_lib::models::FileEntry) -> bool {
    file.archive_path.is_none()
        && !file.is_cloud_placeholder
        && (is_audio(file)
            || matches!(
                crate::ui::components::icons::get_preview_type(&file.name),
                crate::ui::components::icons::PreviewType::Image
                    | crate::ui::components::icons::PreviewType::Pdf
                    | crate::ui::components::icons::PreviewType::Video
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
        let task = crate::ui::preview_jobs::load(move || {
            crate::ui::preview_disk::load_grid(
                &source.path,
                source.stamp.as_ref(),
                source.audio,
                &renderer,
            )
            .map_err(|error| ImageCacheError::Asset(error.into()))
        });
        async move {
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
    file: &oxyde_lib::models::FileEntry,
    pane_id: &str,
    fallback_icon: crate::ui::components::icons::IconType,
    theme: OxydeTheme,
    system: bool,
    spec: crate::ui::style::CardSpec,
) -> impl IntoElement {
    let path = file.path.clone();
    let fallback_path = path.clone();
    let source = Source::for_file(file);
    let owner: SharedString = format!("grid-thumbnail-owner-{pane_id}-{path}").into();
    img(move |window: &mut Window, cx: &mut App| {
        let source = lifecycle::use_source(&source, &owner, window, cx);
        let result = window.use_asset::<GridThumbnailAsset>(&source, cx);
        if let Some(Ok(image)) = &result {
            lifecycle::loaded(&source, image, cx);
        }
        result
    })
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
