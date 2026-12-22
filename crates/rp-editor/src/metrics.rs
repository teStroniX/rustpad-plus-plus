//! Yazı tipi ölçüleri. Hareket ve kaydırma hesapları tam yerleşim yapmadan bunları kullanır.
use crate::unit::{Unit, decode, label};
use egui::FontId;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

pub struct Metrics {
    ctx: egui::Context,
    pub font: FontId,
    pub ppp: f32,
    pub tab: usize,
    pub row_h: f32,
    /// Yazının satır içindeki üst boşluğu.
    pub pad: f32,
    style: (u32, f32),
    /// Izgara hücresi: eş aralıklı yazı tipinde karakter genişliği, değilse geniş bir harf.
    pub cell: f64,
    pub mono: bool,
    ascii: [f32; 128],
    other: Mutex<HashMap<char, f32>>,
}

const PROBE: [char; 4] = [' ', 'i', 'W', '0'];

fn probe(ctx: &egui::Context, font: &FontId) -> [f32; 4] {
    ctx.fonts_mut(|f| PROBE.map(|c| f.glyph_width(font, c)))
}

impl Metrics {
    /// `style`: yazı tipi sürümü ve satır yüksekliği oranı.
    pub fn new(ctx: &egui::Context, font: &FontId, tab: usize, style: (u32, f32)) -> Self {
        let ppp = ctx.pixels_per_point();
        let (ascii, row_h) = ctx.fonts_mut(|f| {
            (
                std::array::from_fn(|i| f.glyph_width(font, (i as u8).max(b' ') as char)),
                f.row_height(font),
            )
        });
        let p = PROBE.map(|c| ascii[c as usize]);
        let text_h = (row_h * ppp).ceil().max(1.0);
        let full = (text_h * style.1.max(1.0)).round();
        let mono = p[0] > 0.0 && p.iter().all(|w| (w - p[0]).abs() < 0.01);
        Self {
            ctx: ctx.clone(),
            font: font.clone(),
            ppp,
            tab,
            row_h: full / ppp,
            pad: ((full - text_h) / 2.0).floor() / ppp,
            style,
            cell: p[if mono { 0 } else { 2 }].max(1.0) as f64,
            mono,
            ascii,
            other: Mutex::default(),
        }
    }

    pub fn is_current(&self, ctx: &egui::Context, font: &FontId, tab: usize, style: (u32, f32)) -> bool {
        self.font == *font
            && self.style == style
            && self.tab == tab
            && self.ppp == ctx.pixels_per_point()
            && probe(ctx, font) == PROBE.map(|c| self.ascii[c as usize])
    }

    pub fn char_width(&self, c: char) -> f32 {
        if let Some(w) = self.ascii.get(c as usize) {
            return *w;
        }
        *self
            .other
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(c)
            .or_insert_with(|| self.ctx.fonts_mut(|f| f.glyph_width(&self.font, c)))
    }

    /// `x` konumundan başlayan parçanın genişliği.
    pub fn width(&self, grid: bool, x: f64, u: &Unit, bytes: &[u8]) -> f64 {
        if grid {
            return u.cols_at((x / self.cell).round() as u64, self.tab) as f64 * self.cell;
        }
        if bytes == b"\t" {
            return self.tab_stop(x) - x;
        }
        if let Some(l) = label(u.kind) {
            return l.chars().map(|c| self.char_width(c) as f64).sum();
        }
        // Birleşen işaretler yer kaplamaz.
        decode(bytes).map_or(0.0, |c| self.char_width(c) as f64)
    }

    /// Orantılı yazı tipinde `x`'ten sonraki sekme durağı.
    pub fn tab_stop(&self, x: f64) -> f64 {
        let stop = (self.tab as f64 * self.char_width(' ') as f64).max(1.0);
        ((x / stop + 1e-3).floor() + 1.0) * stop
    }
}
