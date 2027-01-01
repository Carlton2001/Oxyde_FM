//! « Copy image »: the picture itself on the clipboard, for applications that paste
//! images rather than files. The Viewer copies the image it shows, whole whatever the
//! zoom; the file list's menu copies the one of a file. Browsers copy a still image
//! too: an animation gives the frame shown.
use super::{content::Content, release_image_decoder, Viewer};
use crate::{
    app::{OxydeApp, ToastKind},
    components::icons::{get_preview_type, PreviewType},
    i18n::{FluentArgs, I18nContext, Message},
};
use gpui::{App, AsyncApp, ClipboardItem, Context, Image, ImageFormat, RenderImage};
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    ExtendedColorType, ImageEncoder, RgbaImage,
};
use oxyde_platform_api::{models::FileEntry, platform::ClipboardImage};
use std::{borrow::Cow, future::Future, sync::Arc};

/// Vector sources are rasterized large to stay sharp when zoomed. A copy keeps their own
/// size, or this side when they are smaller: an icon of 24 pixels would be of no use.
const VECTOR_SIDE: u32 = 1024;

type Gate = Arc<crate::app::clipboard::Gate>;

/// Whether « Copy image » applies to a file: a picture the Viewer shows, on disk.
pub(crate) fn copyable_image(file: &FileEntry) -> bool {
    !file.is_dir
        && file.archive_path.is_none()
        && get_preview_type(&file.name) == PreviewType::Image
        && !crate::platform::platform().is_remote_uri(&file.path)
}

struct Picture {
    image: Arc<RenderImage>,
    frame: usize,
    /// The source's own size, when it is a vector.
    natural: Option<(u32, u32)>,
}

/// Straight BGRA pixels, borrowed unless they had to be reduced.
struct Pixels<'a> {
    width: u32,
    height: u32,
    bgra: Cow<'a, [u8]>,
}

impl Picture {
    fn pixels(&self) -> Result<Pixels<'_>, String> {
        let size = self.image.size(self.frame);
        let (width, height) = (size.width.0.max(0) as u32, size.height.0.max(0) as u32);
        let bgra = self
            .image
            .as_bytes(self.frame)
            .filter(|bytes| !bytes.is_empty())
            .ok_or("The image has no pixels")?;
        let reduced = self
            .natural
            .and_then(|natural| vector_size((width, height), natural));
        let Some((to_width, to_height)) = reduced else {
            return Ok(Pixels {
                width,
                height,
                bgra: bgra.into(),
            });
        };
        // The order of the color channels does not matter to a reduction.
        let raster =
            RgbaImage::from_raw(width, height, bgra.to_vec()).ok_or("Invalid image pixels")?;
        let raster = image::imageops::thumbnail(&raster, to_width, to_height);
        Ok(Pixels {
            width: to_width,
            height: to_height,
            bgra: raster.into_raw().into(),
        })
    }
}

/// The size a vector's raster is reduced to for a copy; `None` keeps the raster.
fn vector_size(raster: (u32, u32), natural: (u32, u32)) -> Option<(u32, u32)> {
    let side = raster.0.max(raster.1);
    let wanted = natural.0.max(natural.1).max(VECTOR_SIDE);
    let scaled = |value: u32| {
        let value = u64::from(value) * u64::from(wanted) / u64::from(side);
        (value as u32).max(1)
    };
    (wanted < side).then(|| (scaled(raster.0), scaled(raster.1)))
}

/// A PNG file of the pixels, without an alpha channel when they are all opaque.
fn png(pixels: &Pixels<'_>) -> Result<Vec<u8>, String> {
    let (source, _) = pixels.bgra.as_chunks::<4>();
    let opaque = source.iter().all(|pixel| pixel[3] == 255);
    let (channels, color) = if opaque {
        (3, ExtendedColorType::Rgb8)
    } else {
        (4, ExtendedColorType::Rgba8)
    };
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(source.len() * channels)
        .map_err(|error| error.to_string())?;
    for [blue, green, red, alpha] in source {
        bytes.extend_from_slice(&[*red, *green, *blue, *alpha][..channels]);
    }
    let mut file = Vec::new();
    PngEncoder::new_with_quality(&mut file, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&bytes, pixels.width, pixels.height, color)
        .map_err(|error| error.to_string())?;
    Ok(file)
}

/// Hands the picture to the platform; the PNG file comes back when the interface must
/// write it.
fn publish(picture: &Picture) -> Result<Option<Vec<u8>>, String> {
    let pixels = picture.pixels()?;
    let png = png(&pixels)?;
    let interface_writes = crate::platform::platform().set_clipboard_image(ClipboardImage {
        png: &png,
        width: pixels.width,
        height: pixels.height,
        bgra: &pixels.bgra,
    })?;
    Ok(interface_writes.then_some(png))
}

async fn published(
    load: impl Future<Output = Result<Picture, String>>,
) -> Result<Option<Vec<u8>>, String> {
    let picture = load.await?;
    tokio::task::spawn_blocking(move || publish(&picture))
        .await
        .map_err(|error| error.to_string())?
}

/// Copies the picture `load` gives. The gate is taken before loading, so that files
/// copied meanwhile stay the last copy.
async fn copy(
    gate: Gate,
    load: impl Future<Output = Result<Picture, String>>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let _turn = gate.lock().await;
    let png = published(load).await.inspect_err(|_| gate.copy_failed())?;
    if let Some(png) = png {
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                ImageFormat::Png,
                png,
            )))
        });
    }
    Ok(())
}

impl Viewer {
    pub(super) fn shows_image(&self) -> bool {
        matches!(self.content, Content::Image(..))
    }

    fn picture(&self) -> Option<Picture> {
        let Content::Image(picture) = &self.content else {
            return None;
        };
        let last = picture.full.frame_count().max(1) - 1;
        Some(Picture {
            image: picture.full.clone(),
            frame: self.image_view.frame.min(last),
            natural: picture.natural,
        })
    }

    /// Ctrl+C, in the Viewer's own window: docked, it copies the file selected in the
    /// explorer, which keeps the keyboard.
    pub(super) fn image_shortcut(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if key != "c" || !self.detached || !self.shows_image() {
            return false;
        }
        self.copy_image(cx);
        true
    }

    /// The outcome shows over the image: fullscreen hides the main window's messages.
    pub(super) fn copy_image(&mut self, cx: &mut Context<Self>) {
        if self.copying_image {
            return;
        }
        let (Some(picture), Some(owner)) = (self.picture(), self.owner.upgrade()) else {
            return;
        };
        self.copying_image = true;
        let gate = owner.read(cx).clipboard_gate.clone();
        cx.spawn(async move |this, cx| {
            let result = copy(gate, std::future::ready(Ok(picture)), cx).await;
            let _ = this.update(cx, |this, cx| {
                this.copying_image = false;
                let notice = match result {
                    Ok(()) => cx.i18n().text(Message::ToastImageCopied),
                    Err(error) => failure(error, cx),
                };
                this.show_notice(notice, cx);
            });
        })
        .detach();
    }
}

pub(super) fn failure(error: String, cx: &App) -> gpui::SharedString {
    log::warn!("Viewer could not copy: {error}");
    let mut args = FluentArgs::new();
    args.set("detail", error);
    cx.i18n().text_with_args(Message::ToastFailed, &args)
}

impl OxydeApp {
    /// Copies the picture of an image file, read again unless a Viewer shows it.
    pub(crate) fn execute_copy_image(&mut self, path: String, cx: &mut Context<Self>) {
        let shown = self.viewers.values().find_map(|viewer| {
            let viewer = viewer.read(cx);
            viewer
                .file
                .as_ref()
                .filter(|file| file.path == path)
                .and_then(|_| viewer.picture())
        });
        let gate = self.clipboard_gate.clone();
        let renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let result = match shown {
                Some(picture) => copy(gate, std::future::ready(Ok(picture)), cx).await,
                None => {
                    let load = crate::preview_jobs::load_viewer(move || {
                        crate::image_preview::load_viewer(std::path::Path::new(&path), &renderer)
                            .map(|preview| Picture {
                                image: preview.image,
                                frame: 0,
                                natural: preview.natural_size,
                            })
                    });
                    copy(gate, load, cx).await
                }
            };
            let _ = this.update(cx, |this, cx| {
                // The decoder's memory goes back, unless a Viewer still shows images.
                if !this
                    .viewers
                    .values()
                    .any(|viewer| viewer.read(cx).file.as_ref().is_some_and(copyable_image))
                {
                    release_image_decoder(cx);
                }
                match result {
                    Ok(()) => this.toast(
                        ToastKind::Info,
                        Message::ToastImageCopied,
                        String::new(),
                        0,
                        cx,
                    ),
                    Err(error) => this.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "tests/image_copy.rs"]
mod tests;
