#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod audio_handle_worker;
#[cfg(target_os = "windows")]
mod image_handle_worker;
#[cfg(target_os = "windows")]
mod office_handle_worker;
// The worker only encodes replies.
#[cfg(target_os = "windows")]
#[allow(dead_code, unused_imports)]
#[path = "../../platform-native/preview_protocol.rs"]
mod preview_protocol;

fn main() {
    #[cfg(target_os = "windows")]
    {
        let renderer = std::sync::OnceLock::new();
        if !image_handle_worker::run_if_requested(&|data, policy| {
            // Loading system fonts is expensive and only SVG decoding needs it.
            // Raster images and Office text must not pay this cost per worker.
            let renderer = renderer.get_or_init(|| gpui::SvgRenderer::new(std::sync::Arc::new(())));
            oxyde_preview::svg::decode(
                data,
                policy,
                |bytes, side| {
                    let parsed = renderer.parse_svg(bytes)?;
                    let side = gpui::DevicePixels(side);
                    renderer
                        .render_parsed(&parsed, gpui::SvgSize::Size(gpui::size(side, side)))
                        .map(|image| {
                            let size = image.size(0);
                            (image, size.width.0, size.height.0)
                        })
                },
                |image| image.as_bytes(0),
            )
        }) && !office_handle_worker::run_if_requested()
        {
            audio_handle_worker::run_if_requested();
        }
    }
}
