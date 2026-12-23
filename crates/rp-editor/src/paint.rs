//! Görünen satırların çizimi.
use crate::folds;
use crate::geo::Row;
use crate::layout::RowLayout;
use crate::metrics::Metrics;
use crate::unit::Kind;
use crate::{DiffKind, DiffLayer, EditorOptions, EditorTheme, EditorView};
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use rp_syntax::Span;
use rp_text::{Selection, Snapshot};
use std::ops::Range;
use std::sync::Arc;

pub const MARK_W: f32 = 14.0;
/// Karşılaştırmada satır numarasının sağındaki fark simgesinin yeri.
const DIFF_W: f32 = 14.0;
/// Katlama oklarının yeri.
const FOLD_W: f32 = 14.0;

/// Ekrandaki bir görsel satır ve yerleştirilen dilimi.
pub struct Painted {
    pub row: Row,
    pub y: f32,
    /// Dilimin satır başına göre konumu.
    pub x: f64,
    /// Dilimin bayt başı.
    pub start: usize,
    pub layout: Arc<RowLayout>,
}

/// Son çizilen kare; fare isabeti bununla bulunur.
pub struct Frame {
    /// Çizilen bayt aralıkları: sıralı, ayrık, her biri sınırlı.
    pub visible: Vec<Range<usize>>,
    pub revision: Option<u64>,
    pub rows: Vec<Painted>,
    pub text_left: f32,
    /// Yatay kaydırma; `Painted::x` bundan bağımsızdır.
    pub scroll_x: f64,
    /// Kapalı blokların satır sonundaki kutuları ve satırları.
    pub dots: Vec<(Rect, usize)>,
    /// Oku çizilen satırların tıklanan alanları.
    pub arrows: Vec<(Rect, usize)>,
    /// Son satır görünüyordu.
    pub at_end: bool,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            visible: vec![],
            revision: None,
            rows: vec![],
            text_left: 0.0,
            scroll_x: 0.0,
            dots: vec![],
            arrows: vec![],
            at_end: true,
        }
    }
}

pub struct Canvas<'a> {
    pub p: Painter,
    pub text: Rect,
    pub m: &'a Metrics,
    pub t: &'a EditorTheme,
    pub scroll_x: f64,
    /// İmleç kalınlığı.
    pub caret: f32,
}

impl Painted {
    fn end(&self) -> usize {
        self.start + self.layout.len()
    }

    /// İmleç bu görsel satırda mı durur? Kaydırma sınırındaki konum sonraki satıra aittir.
    fn owns(&self, pos: usize) -> bool {
        self.row.r.contains(&pos) || (pos == self.row.r.end && self.row.is_last())
    }
}

impl Canvas<'_> {
    /// Ekran x'i. Dilim dışındaki konumlar görünümün hemen dışına düşer.
    fn x(&self, r: &Painted, pos: usize) -> f32 {
        if pos < r.start {
            return self.text.left() - 8.0;
        }
        if pos > r.end() {
            return self.text.right() + 8.0;
        }
        self.text.left() + (r.x - self.scroll_x) as f32 + r.layout.x_of(pos - r.start)
    }

    fn fill(&self, r: &Painted, range: Range<usize>, extra: f32, color: Color32) {
        let (a, b) = (self.x(r, range.start), self.x(r, range.end) + extra);
        let min = pos2(a.max(self.text.left() - 8.0), r.y);
        let max = pos2(b.min(self.text.right() + 8.0), r.y + self.m.row_h);
        if max.x > min.x {
            self.p.rect_filled(Rect::from_min_max(min, max), 0.0, color);
        }
    }

    /// Karşılaştırmada satır içindeki değişen bölüm; `w` satır başına göredir.
    pub fn inner(&self, r: &Painted, w: &Range<usize>) {
        let at = r.row.lr.start;
        let (from, to) = (at + w.start, (at + w.end).min(r.row.r.end));
        if from < to && to > r.row.r.start {
            self.fill(r, from..to, 0.0, self.t.diff.inner);
        }
    }

    /// Karşı tarafta fazla olan satırların yeri.
    pub fn gaps(&self, rows: &[Painted], d: &DiffLayer) {
        let band = |top: f32, bottom: f32| {
            let y = top.max(self.text.top())..=bottom.min(self.text.bottom());
            if y.start() < y.end() {
                let r = Rect::from_x_y_ranges(self.text.x_range(), y);
                self.p.rect_filled(r, 0.0, self.t.diff.gap);
            }
        };
        for r in rows {
            band(r.y - d.gap_at(r.row.line) as f32 * self.m.row_h, r.y);
        }
        if let Some(r) = rows.last() {
            let end = r.y + self.m.row_h;
            band(end, end + d.gap_at(r.row.line + 1) as f32 * self.m.row_h);
        }
    }

    pub fn selections(&self, r: &Painted, sels: &[Selection]) {
        let i = sels.partition_point(|s| s.range().end <= r.start);
        for s in sels[i..].iter().take_while(|s| s.range().start <= r.end()) {
            let s = s.range();
            if s.is_empty() || s.start > r.row.r.end {
                continue;
            }
            // Seçilen satır sonu küçük bir çıkıntıyla gösterilir.
            let eol = r.row.is_last() && s.end > r.row.lr.end;
            let extra = if eol { self.m.cell as f32 * 0.6 } else { 0.0 };
            self.fill(r, s.start..s.end.min(r.row.r.end), extra, self.t.selection);
        }
    }

    pub fn matches(&self, r: &Painted, ms: &[Range<usize>], active: Option<usize>) {
        let i = ms.partition_point(|m| m.end < r.start);
        for (k, m) in ms
            .iter()
            .enumerate()
            .skip(i)
            .take_while(|(_, m)| m.start <= r.end())
        {
            let color = if active == Some(k) {
                self.t.match_active
            } else {
                self.t.match_background
            };
            // Boş eşleşme ince çizgi olur.
            let extra = if m.is_empty() { 2.0 } else { 0.0 };
            if m.is_empty() || (m.start < r.row.r.end && m.end > r.row.r.start) {
                self.fill(r, m.start..m.end.min(r.row.r.end), extra, color);
            }
        }
    }

    pub fn bracket(&self, r: &Painted, pos: usize) {
        if r.owns(pos) && pos >= r.start && pos < r.end() {
            let rect = Rect::from_min_max(
                pos2(self.x(r, pos), r.y),
                pos2(self.x(r, pos + 1), r.y + self.m.row_h),
            );
            self.p.rect_filled(rect, 2.0, self.t.bracket.gamma_multiply(0.25));
            self.p
                .rect_stroke(rect, 2.0, Stroke::new(1.0, self.t.bracket), StrokeKind::Inside);
        }
    }

    pub fn text(&self, r: &Painted) {
        let x = self.x(r, r.start);
        for s in &r.layout.segs {
            let left = x + s.x;
            if left < self.text.right() && left + s.galley.size().x > self.text.left() {
                self.p
                    .galley(pos2(left, r.y + self.m.pad), s.galley.clone(), self.t.foreground);
            }
        }
    }

    /// Boşluk işaretleri ve yer tutucu kutuları.
    pub fn marks(&self, r: &Painted, show_whitespace: bool, s: &Snapshot) {
        let x0 = self.x(r, r.start);
        let mid = r.y + self.m.row_h / 2.0;
        let stroke = Stroke::new(1.0, self.t.whitespace);
        for w in r.layout.cells.windows(2) {
            let (a, b) = (x0 + w[0].x, x0 + w[1].x);
            if b < self.text.left() || a > self.text.right() {
                continue;
            }
            match w[0].kind {
                Kind::Raw(_) | Kind::Control(_) => {
                    let rect =
                        Rect::from_min_max(pos2(a + 0.5, r.y + 1.0), pos2(b - 0.5, r.y + self.m.row_h - 1.0));
                    let line = Stroke::new(1.0, self.t.whitespace.gamma_multiply(0.7));
                    self.p.rect_stroke(rect, 2.0, line, StrokeKind::Inside);
                }
                Kind::Space if show_whitespace => {
                    let c = pos2((a + b) / 2.0, mid);
                    self.p
                        .rect_filled(Rect::from_center_size(c, vec2(1.6, 1.6)), 0.0, self.t.whitespace);
                }
                Kind::Tab if show_whitespace => {
                    let tip = pos2(b - 2.0, mid);
                    self.p.line_segment([pos2(a + 2.0, mid), tip], stroke);
                    self.p.line_segment([tip - vec2(3.0, 3.0), tip], stroke);
                    self.p.line_segment([tip - vec2(3.0, -3.0), tip], stroke);
                }
                _ => {}
            }
        }
        if show_whitespace && r.row.is_last() && r.end() == r.row.r.end {
            let name = match (s.byte_at(r.row.lr.end), r.row.lr.end < s.len()) {
                (Some(b'\r'), _) => "CRLF",
                (_, true) => "LF",
                _ => return,
            };
            let mut font = self.m.font.clone();
            font.size *= 0.7;
            let at = pos2(self.x(r, r.row.r.end) + 4.0, mid);
            self.p
                .text(at, Align2::LEFT_CENTER, name, font, self.t.whitespace);
        }
    }

    /// Kapalı bloğun başlığının sonundaki "⋯" kutusu; yerini döner.
    pub fn dots(&self, r: &Painted) -> Rect {
        let h = (self.m.row_h * 0.62).round();
        let left = self.x(r, r.row.r.end) + self.m.cell as f32 * 0.8;
        let min = pos2(left, r.y + ((self.m.row_h - h) / 2.0).round());
        let rect = Rect::from_min_size(min, vec2(h * 1.7, h));
        self.p
            .rect_filled(rect, 3.0, self.t.foreground.gamma_multiply(0.18));
        for i in -1..=1 {
            let c = rect.center() + vec2(i as f32 * h * 0.4, 0.0);
            self.p.circle_filled(c, (h * 0.1).max(1.0), self.t.foreground);
        }
        rect
    }

    /// `column` karakterlik genişliğin sonundaki dikey çizgi.
    pub fn ruler(&self, column: usize) {
        let x = self.text.left() + (column as f64 * self.m.cell - self.scroll_x) as f32;
        if column > 0 && self.text.x_range().contains(x) {
            let x = (x * self.m.ppp).round() / self.m.ppp;
            let line = Stroke::new(1.0, self.t.whitespace.gamma_multiply(0.6));
            self.p.vline(x, self.text.y_range(), line);
        }
    }

    pub fn caret_rect(&self, r: &Painted, pos: usize) -> Option<Rect> {
        (r.owns(pos) && pos >= r.start && pos <= r.end()).then(|| {
            let x = self.x(r, pos);
            let left = x - (self.caret / 2.0).floor();
            Rect::from_min_size(pos2(left, r.y), vec2(self.caret, self.m.row_h))
        })
    }

    pub fn carets(&self, r: &Painted, sels: &[Selection], overwrite: bool) {
        // Baş, seçimin iki ucundan birindedir; aralığa göre arama yeterlidir.
        let i = sels.partition_point(|s| s.range().end < r.start);
        for s in sels[i..].iter().take_while(|s| s.range().start <= r.end()) {
            let Some(rect) = self.caret_rect(r, s.head) else {
                continue;
            };
            if overwrite && s.head < r.end() {
                let end = r.layout.cells[r.layout.cell_at(r.layout.x_of(s.head - r.start) + 0.01) + 1].x;
                let right = self.x(r, r.start) + end;
                let block = Rect::from_min_max(rect.min + vec2(1.0, 0.0), pos2(right, rect.bottom()));
                self.p.rect_filled(block, 0.0, self.t.caret.gamma_multiply(0.45));
            } else {
                self.p.rect_filled(rect, 0.0, self.t.caret);
            }
        }
    }

    /// IME bileşimi imlecin üstüne altı çizili çizilir; bileşim sonundaki imleci döner.
    pub fn preedit(&self, caret: Rect, text: &str) -> Rect {
        let g = self
            .p
            .layout_no_wrap(text.to_owned(), self.m.font.clone(), self.t.foreground);
        let min = caret.min + vec2(1.0, 0.0);
        let rect = Rect::from_min_size(min, vec2(g.size().x, self.m.row_h));
        self.p.rect_filled(rect, 0.0, self.t.background);
        self.p.galley(min + vec2(0.0, self.m.pad), g, self.t.foreground);
        let line = Stroke::new(1.0, self.t.caret);
        self.p.hline(rect.x_range(), rect.bottom() - 1.0, line);
        caret.translate(vec2(rect.width(), 0.0))
    }
}

/// Dilimin renkleri: (dilime göre bitiş, renk); boşluklar ön plan rengidir.
pub fn colors(spans: &[Span], slice: Range<usize>, t: &EditorTheme) -> Vec<(usize, Color32)> {
    let mut out: Vec<(usize, Color32)> = vec![];
    let mut push = |end: usize, c: Color32| match out.last_mut() {
        Some(l) if l.1 == c => l.0 = end,
        _ => out.push((end, c)),
    };
    let mut at = slice.start;
    let i = spans.partition_point(|s| s.range.end <= slice.start);
    for s in spans[i..].iter().take_while(|s| s.range.start < slice.end) {
        if s.range.start > at {
            push(s.range.start - slice.start, t.foreground);
        }
        at = s.range.end.min(slice.end).max(at);
        push(at - slice.start, t.token(s.kind));
    }
    if at < slice.end {
        push(slice.len(), t.foreground);
    }
    out
}

impl EditorView {
    /// Konumun son çizilen karedeki yeri; görünmüyorsa `None`.
    pub fn rect_of(&self, pos: usize) -> Option<Rect> {
        let f = &self.caches.frame;
        let r = f.rows.iter().find(|r| r.owns(pos))?;
        let at = pos.checked_sub(r.start).filter(|n| *n <= r.layout.len())?;
        let x = f.text_left + (r.x - f.scroll_x) as f32 + r.layout.x_of(at);
        let h = f.rows.get(1).map_or(18.0, |n| n.y - f.rows[0].y);
        Some(Rect::from_min_size(pos2(x, r.y), vec2(1.0, h)))
    }
    pub(crate) fn gutter_width(&self, m: &Metrics, o: &EditorOptions, lines: usize) -> f32 {
        if !o.line_numbers {
            return MARK_W + self.diff_width() + self.fold_width(o);
        }
        let digits = (lines.max(1).ilog10() + 1).max(3) as f32;
        MARK_W + digits * m.char_width('0') + 10.0 + self.diff_width() + self.fold_width(o)
    }

    fn diff_width(&self) -> f32 {
        if self.diff.is_some() { DIFF_W } else { 0.0 }
    }

    /// Karşılaştırmada ve süzmede katlama yoktur.
    fn fold_width(&self, o: &EditorOptions) -> f32 {
        if o.folding && self.diff.is_none() && !self.is_filtered() {
            FOLD_W
        } else {
            0.0
        }
    }

    /// Bu noktadaki ok ya da kutunun satırı.
    pub(crate) fn fold_at(&self, p: Pos2) -> Option<usize> {
        let f = &self.caches.frame;
        let hit = f.arrows.iter().chain(&f.dots).find(|(r, _)| r.contains(p));
        hit.map(|h| h.1)
    }

    /// Kapalı bloklarda hep, açıklarda işaretçi kenardayken ok çizer.
    fn paint_arrows(
        &self,
        ui: &egui::Ui,
        s: &Snapshot,
        rect: Rect,
        m: &Metrics,
        t: &EditorTheme,
    ) -> Vec<(Rect, usize)> {
        let hot = ui.rect_contains_pointer(rect);
        let p = ui.painter_at(rect);
        let mut out = vec![];
        for r in self.caches.frame.rows.iter().filter(|r| r.row.is_first()) {
            let folded = self.is_folded(&r.row.lr);
            if !folded && !(hot && folds::opens(s, r.row.line, m.tab)) {
                continue;
            }
            let area = Rect::from_min_size(pos2(rect.right() - FOLD_W - 2.0, r.y), vec2(FOLD_W, m.row_h));
            let over = ui.rect_contains_pointer(area);
            let color = if over || folded {
                t.gutter_active
            } else {
                t.gutter_foreground
            };
            let (c, k) = (area.center(), (m.row_h * 0.2).min(4.0));
            let tip = if folded {
                [vec2(-0.5, -1.0), vec2(0.5, 0.0), vec2(-0.5, 1.0)]
            } else {
                [vec2(-1.0, -0.5), vec2(0.0, 0.5), vec2(1.0, -0.5)]
            };
            p.line(tip.map(|v| c + v * k).to_vec(), Stroke::new(1.5, color));
            out.push((area, r.row.line));
        }
        out
    }

    #[expect(clippy::too_many_arguments)]
    pub(crate) fn paint_gutter(
        &mut self,
        ui: &egui::Ui,
        s: &Snapshot,
        rect: Rect,
        m: &Metrics,
        t: &EditorTheme,
        o: &EditorOptions,
        active: usize,
    ) {
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.gutter_background);
        let fold = self.fold_width(o);
        self.caches.frame.arrows = if fold > 0.0 {
            self.paint_arrows(ui, s, rect, m, t)
        } else {
            vec![]
        };
        let changes = self.changes.as_ref().filter(|_| self.diff.is_none());
        for r in changes.iter().flat_map(|_| &self.caches.frame.rows) {
            let Some(k) = changes.and_then(|d| d.kind_of(r.row.line)) else {
                continue;
            };
            let (x, color) = (rect.right(), t.diff.ticks[k as usize]);
            if k != DiffKind::Removed {
                let bar = Rect::from_min_max(pos2(x - 3.0, r.y), pos2(x, r.y + m.row_h));
                p.rect_filled(bar, 0.0, color);
            } else if r.row.is_first() {
                // Silinen satırların yeri: sınırda küçük bir ok.
                let y = r.y.max(rect.top() + 4.0);
                let tip = vec![pos2(x - 6.0, y - 4.0), pos2(x, y), pos2(x - 6.0, y + 4.0)];
                p.add(egui::Shape::convex_polygon(tip, color, Stroke::NONE));
            }
        }
        for r in self.caches.frame.rows.iter().filter(|r| r.row.is_first()) {
            if self.has_bookmark(&r.row.lr) {
                let c = pos2(rect.left() + MARK_W / 2.0, r.y + m.row_h / 2.0);
                p.circle_filled(c, (m.row_h * 0.28).min(5.0), t.bookmark);
            }
            if o.line_numbers {
                let color = if r.row.line == active {
                    t.gutter_active
                } else {
                    t.gutter_foreground
                };
                let g = p.layout_no_wrap((r.row.line + 1).to_string(), m.font.clone(), color);
                p.galley(
                    pos2(
                        rect.right() - 8.0 - self.diff_width() - fold - g.size().x,
                        r.y + m.pad,
                    ),
                    g,
                    color,
                );
            }
            if let Some(k) = self.diff.as_ref().and_then(|d| d.kind_of(r.row.line)) {
                let c = pos2(rect.right() - 4.0 - DIFF_W / 2.0, r.y + m.row_h / 2.0);
                diff_icon(&p, c, (m.row_h * 0.24).min(5.0), k, t.diff.ticks[k as usize]);
            }
        }
    }
}

/// Eklenen `+`, silinen `−`, değişen nokta: tür, renk ayırt edilemese de anlaşılır.
fn diff_icon(p: &Painter, c: Pos2, r: f32, kind: DiffKind, color: Color32) {
    let s = Stroke::new(2.0, color);
    if kind == DiffKind::Changed {
        p.circle_filled(c, r * 0.8, color);
        return;
    }
    p.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], s);
    if kind == DiffKind::Added {
        p.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tests::theme;
    use rp_syntax::TokenKind;

    #[test]
    fn colors_cover_the_slice() {
        let t = theme();
        let spans: Vec<_> = [2..5, 7..20]
            .into_iter()
            .map(|range| Span {
                range,
                kind: TokenKind::Keyword,
            })
            .collect();
        let (f, k) = (t.foreground, t.token(TokenKind::Keyword));
        assert_eq!(colors(&spans, 0..10, &t), [(2, f), (5, k), (7, f), (10, k)]);
        assert_eq!(colors(&spans, 3..6, &t), [(2, k), (3, f)]);
        assert_eq!(colors(&[], 0..4, &t), [(4, f)]);
        assert_eq!(colors(&[], 4..4, &t), []);
    }
}
