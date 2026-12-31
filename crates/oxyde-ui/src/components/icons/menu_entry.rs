//! The icons Windows gives the entries of its menus. Most are the pictures of programs; some
//! are glyphs of a single shade, black or white, that Oxyde's own theme could hide: they take
//! the color of the text, as Oxyde's icons.
use gpui::{Hsla, RenderImage, Rgba};
use oxyde_platform_api::models::MenuIcon;
use std::sync::{Arc, Mutex};

struct EntryIcon {
    /// BGRA, as `RenderImage` takes it.
    pixels: image::RgbaImage,
    glyph: bool,
    /// The last image made, and the color of its glyph.
    shown: Mutex<Option<(Option<Rgba>, Arc<RenderImage>)>>,
}

/// The image of `icon` in a menu whose text is `ink`. Made once per color: each new image is
/// another texture.
pub(crate) fn shell_entry_icon(icon: &MenuIcon, ink: Hsla) -> Option<Arc<RenderImage>> {
    let icon = icon.rendered(|width, height, pixels| {
        let mut pixels = pixels.to_vec();
        straighten(&mut pixels);
        EntryIcon {
            glyph: is_glyph(&pixels),
            pixels: image::RgbaImage::from_raw(width, height, pixels)
                .expect("MenuIcon validates the BGRA buffer length"),
            shown: Mutex::new(None),
        }
    })?;
    let ink = icon.glyph.then(|| Rgba::from(ink));
    let mut shown = icon.shown.lock().ok()?;
    if let Some((_, image)) = shown.as_ref().filter(|(color, _)| *color == ink) {
        return Some(image.clone());
    }
    let mut pixels = icon.pixels.clone();
    if let Some(ink) = ink {
        let color = [ink.b, ink.g, ink.r].map(|channel| (channel * 255.0).round() as u8);
        for pixel in pixels.pixels_mut() {
            pixel.0[..3].copy_from_slice(&color);
        }
    }
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    *shown = Some((ink, image.clone()));
    Some(image)
}

/// Menu bitmaps have their colors multiplied by their opacity, which darkens the edges when
/// drawn as they are. One that breaks this rule is left alone.
fn straighten(pixels: &mut [u8]) {
    let multiplied = |pixel: &[u8; 4]| pixel[..3].iter().all(|channel| *channel <= pixel[3]);
    if !pixels.as_chunks::<4>().0.iter().all(multiplied) {
        return;
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            // A transparent pixel has no color to give back.
            if let Some(color) = (u16::from(*channel) * 255).checked_div(alpha) {
                *channel = color as u8;
            }
        }
    }
}

/// Whether what is drawn is of a single shade of gray, which only its outline tells. Faint
/// pixels do not count: little is left of their color.
fn is_glyph(pixels: &[u8]) -> bool {
    let (mut darkest, mut lightest) = (u8::MAX, u8::MIN);
    for pixel in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] >= 64)
    {
        let low = pixel[..3].iter().copied().min().unwrap_or(0);
        let high = pixel[..3].iter().copied().max().unwrap_or(0);
        if high - low > 8 {
            return false;
        }
        darkest = darkest.min(low);
        lightest = lightest.max(high);
    }
    darkest <= lightest && lightest - darkest <= 24
}

#[cfg(test)]
#[path = "tests/menu_entry.rs"]
mod tests;
