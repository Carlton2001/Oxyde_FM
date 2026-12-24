use gpui::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

// Every file of an embedded folder ends up in the executable. The other folders of
// `assets` hold what only one system or the build needs.
#[derive(RustEmbed)]
#[folder = "../../assets/fonts/"]
struct Fonts;

#[derive(RustEmbed)]
#[folder = "../../assets/icons/"]
#[prefix = "icons/"]
struct Icons;

#[derive(RustEmbed)]
#[folder = "../../assets/visuals/"]
#[prefix = "visuals/"]
struct Visuals;

// GPUI's Linux text system loads every face at its default instance and
// ignores the variable `wght` axis, so bold Inter would render as Regular.
// Static instances of the weights the interface uses restore them there.
#[cfg(target_os = "linux")]
#[derive(RustEmbed)]
#[folder = "../../assets/fonts-linux/"]
struct LinuxStaticFonts;

// SVG units in Lucide's 24 × 24 viewBox; scales with the rendered icon size.
const ICON_STROKE_WIDTH: &str = "1.375";

#[derive(Default)]
pub struct EmbeddedAssetSource;

impl EmbeddedAssetSource {
    pub fn new() -> Self {
        Self
    }

    pub fn load_fonts(&self, cx: &gpui::App) -> Result<()> {
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut embedded_fonts: Vec<_> = Fonts::iter()
            .filter(|path| path.ends_with(".ttf") || path.ends_with(".otf"))
            .filter_map(|path| Fonts::get(&path))
            .map(|file| file.data)
            .collect();
        #[cfg(target_os = "linux")]
        embedded_fonts.extend(
            LinuxStaticFonts::iter()
                .filter(|path| path.ends_with(".ttf"))
                .filter_map(|path| LinuxStaticFonts::get(&path))
                .map(|file| file.data),
        );
        cx.text_system().add_fonts(embedded_fonts)?;
        Ok(())
    }
}

impl AssetSource for EmbeddedAssetSource {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // Rust-embed handles paths with standard separators, even on Windows
        match Icons::get(path).or_else(|| Visuals::get(path)) {
            Some(file) => {
                if path.starts_with("icons/") && path.ends_with(".svg") {
                    let source = std::str::from_utf8(&file.data)?;
                    // Only override the root's default stroke. Keep official paths
                    // and any deliberate per-shape stroke overrides intact.
                    if let Some(root_end) = source.find('>') {
                        let root = &source[..root_end];
                        if root.contains("stroke-width=\"2\"") {
                            let root = root.replacen(
                                "stroke-width=\"2\"",
                                &format!("stroke-width=\"{ICON_STROKE_WIDTH}\""),
                                1,
                            );
                            return Ok(Some(Cow::Owned(
                                format!("{root}{}", &source[root_end..]).into_bytes(),
                            )));
                        }
                    }
                }
                Ok(Some(file.data))
            }
            None => Ok(None),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut result = Vec::new();
        let prefix = if path.is_empty() {
            "".to_string()
        } else {
            let p = path.trim_end_matches('/');
            format!("{}/", p)
        };

        for embedded_path in Icons::iter().chain(Visuals::iter()) {
            if embedded_path.starts_with(&prefix) {
                result.push(SharedString::from(embedded_path.to_string()));
            }
        }
        Ok(result)
    }
}
