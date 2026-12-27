use super::*;

/// The pixels shown for a row of `pixels`, in a menu whose text is `ink`.
fn shown(pixels: &[[u8; 4]], ink: u32) -> Vec<u8> {
    let icon = MenuIcon::new(pixels.len() as u32, 1, pixels.concat()).unwrap();
    let image = shell_entry_icon(&icon, gpui::rgb(ink).into()).unwrap();
    image.as_bytes(0).unwrap().to_vec()
}

#[test]
fn a_glyph_takes_the_color_of_the_text_and_keeps_its_edges() {
    let black = [[0, 0, 0, 255], [0, 0, 0, 100], [0, 0, 0, 0]];
    assert_eq!(shown(&black, 0x102030), inked(&[255, 100, 0]));
    // White, its edge multiplied by its opacity.
    let white = [[223, 223, 223, 255], [112, 112, 112, 128]];
    assert_eq!(shown(&white, 0x102030), inked(&[255, 128]));
}

fn inked(opacities: &[u8]) -> Vec<u8> {
    let pixel = |opacity: &u8| [0x30, 0x20, 0x10, *opacity];
    opacities.iter().flat_map(pixel).collect()
}

#[test]
fn a_picture_keeps_its_colors() {
    let orange = [[0, 88, 197, 255], [0, 44, 98, 128]];
    let straight = [[0, 88, 197, 255], [0, 87, 195, 128]];
    assert_eq!(shown(&orange, 0xffffff), straight.concat());
    // Black and white, as the icon of a program.
    let shades = [[0, 0, 0, 255], [255, 255, 255, 255]];
    assert_eq!(shown(&shades, 0x102030), shades.concat());
}

#[test]
fn an_image_is_made_again_for_another_color_only() {
    let icon = MenuIcon::new(1, 1, vec![0, 0, 0, 255]).unwrap();
    let image = |ink: u32| shell_entry_icon(&icon, gpui::rgb(ink).into()).unwrap();
    assert!(Arc::ptr_eq(&image(0xffffff), &image(0xffffff)));
    assert!(!Arc::ptr_eq(&image(0xffffff), &image(0x000000)));
}
