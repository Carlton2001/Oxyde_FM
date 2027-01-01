use super::anchored_offset;
use gpui::{point, px, RenderImage};

#[test]
fn zoom_keeps_the_pixel_under_the_pointer_fixed() {
    let base_center = point(px(300.0), px(200.0));
    let offset = point(px(40.0), px(-20.0));
    let cursor = point(px(180.0), px(120.0));
    let center = base_center + offset;
    for ratio in [0.5, 1.0, 2.0, 4.0] {
        let next = anchored_offset(offset, cursor, center, ratio);
        let pixel_after = base_center + next + (cursor - center) * ratio;
        assert_eq!(pixel_after, cursor);
    }
}

#[test]
fn an_animation_frame_tells_how_long_it_lasts_still() {
    use std::time::Duration;
    let frame = || {
        image::Frame::from_parts(
            image::RgbaImage::new(1, 1),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        )
    };
    let picture = RenderImage::new(vec![frame(), frame()]);
    let at = |ms| super::animation_frame(&picture, Duration::from_millis(ms));
    assert_eq!(at(0), (0, Duration::from_millis(100)));
    assert_eq!(at(130), (1, Duration::from_millis(70)));
    assert_eq!(at(230), (0, Duration::from_millis(70)));
}
