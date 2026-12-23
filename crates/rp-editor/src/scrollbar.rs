//! Kaydırma çubukları ve üzerlerindeki eşleşme/yer imi işaretleri.
use crate::metrics::Metrics;
use crate::rows::RowMap;
use crate::{DiffLayer, EditorTheme, EditorView, nav};
use egui::{Color32, Id, Rect, Sense, pos2, vec2};
use rp_text::Snapshot;
use std::ops::Range;
use std::sync::Arc;

pub const SIZE: f32 = 12.0;
const MIN_THUMB: f32 = 24.0;

/// Çubuk geometrisi; birim, içerikle aynı (satır ya da nokta).
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub track: f32,
    pub total: f64,
    pub page: f64,
}

impl Bar {
    pub fn needed(&self) -> bool {
        self.total > self.page * 1.000_001
    }
    pub fn thumb(&self) -> f32 {
        (self.track as f64 * self.page / self.total).max(MIN_THUMB.min(self.track / 2.0) as f64) as f32
    }
    pub fn offset(&self, pos: f64) -> f32 {
        let max = (self.total - self.page).max(1e-9);
        ((self.track - self.thumb()) as f64 * (pos / max).clamp(0.0, 1.0)) as f32
    }
    pub fn pos(&self, offset: f32) -> f64 {
        let free = (self.track - self.thumb()).max(1.0);
        (offset / free).clamp(0.0, 1.0) as f64 * (self.total - self.page).max(0.0)
    }
}

#[derive(PartialEq)]
struct TickKey {
    revision: u64,
    lines: usize,
    height: u32,
    /// Listelerin ucuz parmak izi.
    marks: [(usize, usize, usize, usize); 2],
    map: (usize, usize),
    changes: usize,
}

#[derive(Default)]
pub struct TickCache {
    key: Option<TickKey>,
    matches: Vec<f32>,
    bookmarks: Vec<f32>,
    diff: Vec<(f32, u8)>,
}

#[cfg(test)]
impl TickCache {
    pub fn diff_len(&self) -> usize {
        self.diff.len()
    }
    pub fn len(&self) -> usize {
        self.matches.len()
    }
}

/// Sıralı konumlar için piksel başına en fazla bir işaret; maliyet liste boyuna bağlı değildir.
fn ticks(s: &Snapshot, d: &RowMap, n: usize, at: impl Fn(usize) -> usize, h: f32) -> Vec<f32> {
    let lines = nav::known_lines(s);
    let total = d.rows(lines);
    let rows = (h / 2.0).max(1.0) as usize;
    let (mut out, mut from) = (vec![], 0);
    while from < n {
        let y = d.row_of(s.line_of(at(from).min(s.len()))) * rows / total;
        out.push(y as f32 * 2.0);
        // Sonraki piksel satırının ilk belge satırı.
        let line = d.line_at(((y + 1) * total).div_ceil(rows));
        let Some(p) = s.line_start(line).filter(|_| line < lines) else {
            break;
        };
        let (mut lo, mut hi) = (from + 1, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if at(mid) < p { lo = mid + 1 } else { hi = mid }
        }
        from = lo;
    }
    out
}

/// Fark işaretleri: (y, `DiffKind` bitleri), piksel başına en fazla bir işaret. Büyük belgede farklı
/// türden komşu farklar aynı piksele düşer; hiçbiri diğerini gizlememelidir.
fn diff_ticks(d: &DiffLayer, map: &RowMap, lines: usize, h: f32) -> Vec<(f32, u8)> {
    let rows = (h / 2.0).max(1.0) as usize;
    let total = map.rows(lines);
    // Büyük silmeden sonraki karede katman henüz eski satırları gösterebilir.
    let y = |l: usize| (map.row_of(l) * rows / total).min(rows - 1);
    let mut kinds = vec![0u8; rows];
    for (r, k) in &d.lines {
        for i in &mut kinds[y(r.start)..=y(r.end.max(r.start + 1) - 1)] {
            *i |= 1 << *k as u8;
        }
    }
    let marks = kinds.iter().enumerate().filter(|(_, k)| **k != 0);
    marks.map(|(i, k)| (i as f32 * 2.0, *k)).collect()
}

fn print_of(n: usize, at: impl Fn(usize) -> usize, ptr: usize) -> (usize, usize, usize, usize) {
    if n == 0 {
        return (0, 0, 0, 0);
    }
    (n, ptr, at(0) ^ at(n / 2).rotate_left(21), at(n - 1))
}

impl EditorView {
    /// Tutamacı sürükler; yeni konumu döner.
    fn drag_bar(ui: &egui::Ui, id: Id, rect: Rect, bar: Bar, pos: f64, axis: usize) -> (Option<f64>, bool) {
        let r = ui.interact(rect, id, Sense::click_and_drag());
        let p = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on());
        let Some(p) = p else {
            ui.data_mut(|d| d.remove::<f32>(id));
            return (None, r.hovered());
        };
        let local = p[axis] - rect.min[axis];
        // Tutamacın dışına basılınca ortası işaretçiye gelir.
        let grab = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_else(|| {
            let g = local - bar.offset(pos);
            if (0.0..=bar.thumb()).contains(&g) {
                g
            } else {
                bar.thumb() / 2.0
            }
        });
        ui.data_mut(|d| d.insert_temp(id, grab));
        (Some(bar.pos(local - grab)), true)
    }

    fn paint_thumb(
        p: &egui::Painter,
        rect: Rect,
        bar: Bar,
        pos: f64,
        axis: usize,
        hot: bool,
        t: &EditorTheme,
    ) {
        let mut min = rect.min;
        min[axis] += bar.offset(pos);
        let mut size = vec2(SIZE, SIZE);
        size[axis] = bar.thumb();
        let thumb = Rect::from_min_size(min, size).shrink(2.0);
        let color = t.foreground.gamma_multiply(if hot { 0.45 } else { 0.25 });
        p.rect_filled(thumb, 4.0, color);
    }

    /// `pos`/`page` satır biriminde.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn vertical_bar(
        &mut self,
        ui: &egui::Ui,
        s: &Snapshot,
        m: &Metrics,
        rect: Rect,
        pos: f64,
        page: f64,
        t: &EditorTheme,
    ) {
        let lines = nav::known_lines(s);
        let bar = Bar {
            track: rect.height(),
            total: self.row_map().rows(lines) as f64,
            page,
        };
        let id = self.state.id.egui().with("v");
        let (to, hot) = Self::drag_bar(ui, id, rect, bar, pos, 1);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.background);
        if bar.needed() {
            if let Some(to) = to {
                match self.aligned() {
                    Some(d) => {
                        self.state.reveal = None;
                        self.set_top_row(s, &d, to);
                    }
                    None => self.scroll_to_line_pos(s, m, to),
                }
                ui.ctx().request_repaint();
            }
            Self::paint_thumb(&p, rect, bar, to.unwrap_or(pos), 1, hot, t);
        }
        self.update_ticks(s, rect.height());
        let tick = |y: &f32, x: Range<f32>, c: Color32| {
            let min = pos2(rect.left() + x.start, rect.top() + y);
            p.rect_filled(Rect::from_min_size(min, vec2(x.end - x.start, 2.0)), 0.0, c);
        };
        let c = &self.caches.ticks;
        for (y, kinds) in &c.diff {
            // Aynı pikseldeki türler genişliği paylaşır.
            let part = SIZE / kinds.count_ones() as f32;
            let shown = (0..3).filter(|k| kinds & (1 << k) != 0);
            for (i, k) in shown.enumerate() {
                let x = i as f32 * part;
                tick(y, x..x + part, t.diff.ticks[k]);
            }
        }
        c.matches.iter().for_each(|y| tick(y, 5.0..SIZE, t.match_active));
        c.bookmarks.iter().for_each(|y| tick(y, 0.0..4.0, t.bookmark));
    }

    fn update_ticks(&mut self, s: &Snapshot, h: f32) {
        let (ms, bs) = (&self.matches, &self.bookmarks);
        let map = self.row_map();
        let key = TickKey {
            revision: s.revision(),
            lines: nav::known_lines(s),
            height: h as u32,
            marks: [
                print_of(ms.len(), |i| ms[i].start, ms.as_ptr() as usize),
                print_of(bs.len(), |i| bs[i], bs.as_ptr() as usize),
            ],
            map: map.id(),
            changes: self.changes.as_ref().map_or(0, |d| Arc::as_ptr(d) as usize),
        };
        let c = &mut self.caches.ticks;
        if c.key.as_ref() != Some(&key) {
            c.matches = ticks(s, &map, ms.len(), |i| ms[i].start, h);
            c.bookmarks = ticks(s, &map, bs.len(), |i| bs[i], h);
            let d = map.diff.as_deref().or(self.changes.as_deref());
            c.diff = d.map(|d| diff_ticks(d, &map, key.lines, h)).unwrap_or_default();
            c.key = Some(key);
        }
    }

    pub(crate) fn horizontal_bar(&mut self, ui: &egui::Ui, rect: Rect, t: &EditorTheme) {
        let bar = Bar {
            track: rect.width(),
            total: self.state.content_w,
            page: rect.width() as f64,
        };
        let id = self.state.id.egui().with("h");
        let (to, hot) = Self::drag_bar(ui, id, rect, bar, self.state.scroll.x, 0);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.background);
        if let Some(x) = to {
            self.state.scroll.x = x;
            self.state.reveal = None;
            ui.ctx().request_repaint();
        }
        Self::paint_thumb(&p, rect, bar, self.state.scroll.x, 0, hot, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    #[test]
    fn neighbouring_differences_share_a_pixel() {
        use crate::DiffKind::*;
        let mut d = DiffLayer::default();
        d.mark(150_000..150_001, Changed);
        d.mark(150_001..150_002, Removed);
        d.mark(150_010..150_011, Added);
        let map = RowMap {
            diff: Some(Arc::new(d.clone())),
            hidden: None,
        };
        let t = diff_ticks(&d, &map, 300_000, 400.0);
        assert_eq!(t, [(200.0, 0b111)]);
    }

    #[test]
    fn bar_is_proportional_and_invertible() {
        let b = Bar {
            track: 500.0,
            total: 1000.0,
            page: 100.0,
        };
        assert_eq!(b.thumb(), 50.0);
        for p in [0.0, 1.0, 450.0, 900.0] {
            assert!((b.pos(b.offset(p)) - p).abs() < 0.01);
        }
        let huge = Bar {
            track: 500.0,
            total: 1e8,
            page: 50.0,
        };
        assert_eq!(huge.thumb(), MIN_THUMB);
        assert_eq!(huge.offset(1e8), 500.0 - MIN_THUMB);
    }

    #[test]
    fn ticks_are_bounded_by_pixels() {
        let s = Buffer::from_bytes(b"x\n".repeat(100_000)).snapshot();
        let calls = std::cell::Cell::new(0);
        let at = |i: usize| {
            calls.set(calls.get() + 1);
            i * 2
        };
        let t = ticks(&s, &RowMap::default(), 100_000, at, 400.0);
        assert!(t.len() <= 200 && t.len() >= 199, "{}", t.len());
        assert!(calls.get() < 200 * 20);
        assert_eq!(ticks(&s, &RowMap::default(), 1, |_| 100_000, 400.0), [198.0]);
    }
}
