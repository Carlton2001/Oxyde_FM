#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
fn main() {
    #[cfg(target_os = "windows")]
    {
        let renderer = std::sync::OnceLock::new();
        if !oxyde_lib::commands::image_handle_worker::run_if_requested(&|data, policy| {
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
        }) && !oxyde_lib::commands::office_handle_worker::run_if_requested()
        {
            oxyde_lib::commands::audio_handle_worker::run_if_requested();
        }
    }
}
