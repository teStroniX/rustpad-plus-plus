//! Kaydırma konumu, sınırlama ve imleci görünür yapma.
use crate::EditorView;
use crate::geo::Row;
use crate::metrics::Metrics;
use crate::nav;
use crate::state::Reveal;
use rp_text::Snapshot;

/// Görünen satır biriminde konum: satırın sırası (`index`) + satır içi kesir.
pub fn line_pos(wrapped: bool, index: usize, row: &Row, frac: f64) -> f64 {
    if !wrapped || row.lr.is_empty() {
        return index as f64 + frac;
    }
    let off = (row.r.start - row.lr.start) as f64 + frac * row.r.len() as f64;
    index as f64 + off / row.lr.len() as f64
}

impl EditorView {
    pub(crate) fn rows_in_view(&self, m: &Metrics) -> f64 {
        (self.state.view.y / m.row_h).max(1.0) as f64
    }

    /// Görsel satır biriminde kaydırır.
    pub(crate) fn scroll_rows(&mut self, s: &Snapshot, m: &Metrics, delta: f64) {
        if let Some(d) = self.aligned() {
            let row = self.top_row(s, &d) + delta;
            return self.set_top_row(s, &d, row);
        }
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let sc = &mut self.state.scroll;
        let row = g.shown_row_at(sc.top);
        let want = sc.frac + delta;
        let n = want.floor();
        let (row, done) = g.step(row, n as i64);
        sc.top = row.r.start;
        sc.frac = if done == n as i64 {
            want - n
        } else if n < 0.0 {
            0.0
        } else {
            0.999
        };
        self.clamp_scroll(s, m);
    }

    /// Son satır görünümün altından yukarı çıkmaz.
    pub(crate) fn clamp_scroll(&mut self, s: &Snapshot, m: &Metrics) {
        let v = self.rows_in_view(m).max(1.0);
        self.state.page = v;
        if let Some(d) = self.aligned() {
            let row = self.top_row(s, &d);
            self.set_top_row(s, &d, row);
            self.state.scroll.x = self.state.scroll.x.max(0.0);
            return;
        }
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let sc = &mut self.state.scroll;
        let row = g.shown_row_at(sc.top.min(s.len()));
        sc.top = row.r.start;
        let last = g.rows() - 1;
        if g.index_of(row.line) + v.ceil() as usize >= last {
            let end = nav::line_range(s, g.line_at(last)).end;
            let bottom = g.row_at(end);
            let back = (v - 1.0).ceil();
            let (r, done) = g.step(bottom, -(back as i64));
            let max = if -done < back as i64 {
                (0, 0.0)
            } else {
                (r.r.start, back - (v - 1.0))
            };
            if (sc.top, sc.frac) > max {
                (sc.top, sc.frac) = max;
            }
        }
        if self.state.wrap.is_some() {
            sc.x = 0.0;
        }
        sc.x = sc.x.max(0.0);
    }

    /// Görünen satır birimindeki konuma gider (kaydırma çubuğu, minimap).
    pub(crate) fn scroll_to_line_pos(&mut self, s: &Snapshot, m: &Metrics, pos: f64) {
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let pos = pos.clamp(0.0, (g.rows() - 1) as f64 + 0.999_999);
        let line = g.line_at(pos.floor() as usize);
        let row = g.line_row(line);
        if let Some(d) = self.diff.as_ref().filter(|_| g.wrap.is_none()) {
            let top = d.row_of(line) as f64 + pos.fract();
            self.state.reveal = None;
            return self.set_top_row(s, &d.clone(), top);
        }
        let sc = &mut self.state.scroll;
        if g.wrap.is_none() {
            (sc.top, sc.frac) = (row.r.start, pos.fract());
        } else {
            let off = (pos.fract() * row.lr.len() as f64) as usize;
            sc.top = g.row_at(nav::floor(s, &row.lr, row.lr.start + off)).r.start;
            sc.frac = 0.0;
        }
        self.state.reveal = None;
        self.clamp_scroll(s, m);
    }

    /// Belgenin sonunu gösterir; imleci oynatmaz.
    pub fn scroll_to_end(&mut self) {
        self.state.reveal = Some(Reveal::End);
    }

    /// Son çizilen karede belgenin sonu görünüyor muydu? Hiç çizilmediyse `true`.
    pub fn at_end(&self) -> bool {
        self.state.reveal == Some(Reveal::End) || self.caches.frame.at_end
    }

    /// Bekleyen `reveal` isteğini uygular.
    pub(crate) fn reveal_now(&mut self, s: &Snapshot, m: &Metrics) {
        let Some(mode) = self.state.reveal else { return };
        if mode == Reveal::End {
            self.state.reveal = None;
            return self.scroll_rows(s, m, nav::known_lines(s) as f64);
        }
        let v = self.rows_in_view(m);
        let head = self.primary().head;
        let aligned = self.aligned();
        if let Some(d) = &aligned {
            let (row, top) = (d.row_of(nav::line_at(s, head).0) as f64, self.top_row(s, d));
            let gap = d.gap_at(nav::line_at(s, head).0) as f64;
            let back = if mode == Reveal::Gap && gap > (v - 1.0) / 2.0 {
                Some(gap + 2.0)
            } else if mode != Reveal::Nearest || (row - top).abs() > 3.0 * v {
                Some((v - 1.0) / 2.0)
            } else if row < top {
                Some(0.0)
            } else {
                (row + 1.0 > top + v).then_some(v - 1.0)
            };
            if let Some(b) = back {
                self.set_top_row(s, d, row - b.max(0.0));
            }
        }
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let sc = &mut self.state.scroll;
        let row = g.shown_row_at(head);
        let top = g.shown_row_at(sc.top);
        let near = v.ceil() as i64;
        // Görünümdeki uzaklık (satır); çok uzaksa `None`.
        let dist = if g.wrap.is_none() {
            Some(g.index_of(row.line) as i64 - g.index_of(top.line) as i64).filter(|d| d.abs() <= 2 * near)
        } else {
            let (from, to) = if row.r.start < top.r.start {
                (&row, &top)
            } else {
                (&top, &row)
            };
            let (mut r, mut n) = (from.clone(), 0);
            while r.r.start < to.r.start && n <= 2 * near {
                match g.next_row(&r) {
                    Some(x) => r = x,
                    None => break,
                }
                n += 1;
            }
            (r.r.start == to.r.start).then_some(if row.r.start < top.r.start { -n } else { n })
        };
        let back = match (mode, dist) {
            (Reveal::Center | Reveal::Gap, _) | (_, None) => Some((v - 1.0) / 2.0),
            (_, Some(d)) if (d as f64) < sc.frac => Some(0.0),
            (_, Some(d)) if d as f64 + 1.0 > sc.frac + v => Some(v - 1.0),
            _ => None,
        };
        if let Some(b) = back.map(|b| b.max(0.0)).filter(|_| aligned.is_none()) {
            let (r, done) = g.step(row.clone(), -(b.ceil() as i64));
            sc.top = r.r.start;
            sc.frac = if -done < b.ceil() as i64 {
                0.0
            } else {
                b.ceil() - b
            };
        }
        let mut settled = true;
        if g.wrap.is_none() {
            let x = g.x_of(&row, head);
            let (w, pad) = (self.state.view.x as f64, 4.0 * m.cell);
            if x < sc.x + pad.min(sc.x) {
                sc.x = (x - pad).max(0.0);
            } else if x > sc.x + (w - pad).max(m.cell) {
                sc.x = x - (w - pad).max(m.cell);
            }
            // Dev satırda sütun henüz tahminse sonraki karede düzeltilir.
            settled = !g.is_long(&row) || g.cols.is_scanned(&row.r, head.saturating_sub(row.r.start));
        }
        if settled {
            self.state.reveal = None;
        }
        self.clamp_scroll(s, m);
    }
}
