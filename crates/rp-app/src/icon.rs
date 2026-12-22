//! Uygulama simgesi; kodla çizilir.
use egui::IconData;

include!("icon_art.rs");

const SIZE: usize = 64;

pub fn app_icon() -> IconData {
    IconData {
        rgba: draw(SIZE),
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_transparent_corners_and_ink() {
        let i = app_icon();
        assert_eq!(i.rgba.len(), SIZE * SIZE * 4);
        assert_eq!(i.rgba[3], 0);
        let at = |x: usize, y: usize| &i.rgba[(y * SIZE + x) * 4..][..4];
        assert_eq!(at(30, 17), [255, 255, 255, 255]);
    }
}
