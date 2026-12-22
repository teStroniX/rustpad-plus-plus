//! Uygulama simgesi; kodla çizilir.
use egui::IconData;

const SIZE: usize = 64;

/// Yuvarlatılmış bakır kare üzerinde metin satırları ve "++".
pub fn app_icon() -> IconData {
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let shape = coverage(rounded(px, py, 32.0, 32.0, 30.0, 30.0, 14.0));
            let k = py / SIZE as f32;
            let mut c = [232.0 - 50.0 * k, 147.0 - 62.0 * k, 95.0 - 55.0 * k];
            let ink = INK
                .iter()
                .map(|&(cx, cy, w, h)| coverage(rounded(px, py, cx, cy, w, h, h.min(w))))
                .fold(0.0, f32::max);
            for v in &mut c {
                *v += (255.0 - *v) * ink;
            }
            rgba.extend(c.map(|v| v as u8));
            rgba.push((shape * 255.0) as u8);
        }
    }
    IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

/// Merkez ve yarı boyutlarla beyaz çubuklar.
const INK: [(f32, f32, f32, f32); 7] = [
    (30.0, 17.0, 16.0, 2.5),
    (25.0, 27.0, 11.0, 2.5),
    (28.0, 37.0, 14.0, 2.5),
    (33.0, 49.0, 6.0, 2.2),
    (33.0, 49.0, 2.2, 6.0),
    (48.0, 49.0, 6.0, 2.2),
    (48.0, 49.0, 2.2, 6.0),
];

/// Yuvarlatılmış dikdörtgene işaretli uzaklık.
fn rounded(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (dx, dy) = ((x - cx).abs() - hw + r, (y - cy).abs() - hh + r);
    dx.max(dy).min(0.0) + dx.max(0.0).hypot(dy.max(0.0)) - r
}

fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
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
