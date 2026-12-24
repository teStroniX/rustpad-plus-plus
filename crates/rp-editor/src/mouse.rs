//! Fare: tıklama, sözcük/satır seçimi, sürükleme, çoklu imleç ve sütun seçimi.
use crate::geo::Row;
use crate::metrics::Metrics;
use crate::{EditorView, nav};
use egui::{Event, PointerButton, Pos2, Rect};
use rp_text::{Selection, Snapshot};
use std::ops::Range;

/// Değişiklik işaretinin tıklanan genişliği.
const CHANGE_W: f32 = 8.0;
/// Sütun seçiminin kapsayacağı en fazla görsel satır.
const MAX_COLUMN_ROWS: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Char,
    Word,
    Line,
}

#[derive(Clone, Debug)]
enum Drag {
    Text {
        anchor: Range<usize>,
        unit: Unit,
        /// Ctrl ile korunan diğer imleçler.
        keep: Vec<Selection>,
    },
    Column {
        pos: usize,
        x: f64,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Mouse {
    drag: Option<Drag>,
    last: Option<(f64, Pos2, u32)>,
    /// Tıklanan değişiklik işaretinin satırı.
    pub change: Option<usize>,
}

struct Hit {
    row: Row,
    /// En yakın imleç konumu.
    near: usize,
    /// Altındaki parçanın başı.
    under: usize,
    x: f64,
}

impl EditorView {
    fn hit(&mut self, s: &Snapshot, m: &Metrics, text: Rect, pos: Pos2) -> Hit {
        let x = (pos.x - text.left()) as f64 + self.state.scroll.x;
        let y = pos.y.clamp(text.top(), text.bottom() - 1.0);
        let f = &self.caches.frame;
        let painted = (f.revision == Some(s.revision()) && !f.rows.is_empty()).then(|| {
            // Karşılaştırmada satırların arasında boşluk olabilir; boşluk üstteki satırındır.
            let i = f.rows.partition_point(|r| r.y <= y).max(1) - 1;
            &f.rows[i]
        });
        let row = match painted {
            Some(p) => {
                // Kullanıcının gördüğü yerleşim: gerçek harf konumları.
                let local = (x - p.x) as f32;
                let (from, to) = (p.start, p.start + p.layout.len());
                let left_ok = from == p.row.r.start || local >= 0.0;
                if left_ok && (to == p.row.r.end || local <= p.layout.width()) {
                    let near = from + p.layout.hit(local);
                    let under = from + p.layout.cells[p.layout.cell_at(local)].off as usize;
                    let row = p.row.clone();
                    let near = self.caches.geo(s, m, self.state.wrap).clamp_to_row(&row, near);
                    return Hit { row, near, under, x };
                }
                p.row.clone()
            }
            None => {
                let dy = ((y - text.top()) / m.row_h) as f64 + self.state.scroll.frac;
                let line = self.aligned().map(|d| {
                    let above = ((y - text.top()) / m.row_h) as f64;
                    d.line_at((self.top_row(s, &d) + above) as usize)
                });
                let mut g = self.caches.geo(s, m, self.state.wrap);
                match line {
                    Some(l) => {
                        let last = g.lines() - 1;
                        g.line_row(l.min(last))
                    }
                    None => {
                        let top = g.row_at(self.state.scroll.top);
                        g.step(top, dy as i64).0
                    }
                }
            }
        };
        let near = self.caches.geo(s, m, self.state.wrap).pos_at(&row, x);
        Hit {
            row,
            near,
            under: near,
            x,
        }
    }

    /// İşaretçinin üstünde durduğu değişiklik işaretinin satırı.
    pub(crate) fn change_at(&self, pos: Pos2) -> Option<usize> {
        let d = self.changes.as_ref().filter(|_| self.diff.is_none())?;
        let f = &self.caches.frame;
        if !(f.text_left - CHANGE_W..f.text_left).contains(&pos.x) {
            return None;
        }
        let h = self.caches.row_height()?;
        let at = |y: f32| {
            let r = f.rows.iter().find(|r| r.y <= y && y < r.y + h)?;
            d.kind_of(r.row.line).map(|k| (r.row.line, k))
        };
        // Silinen satırın oku iki satırın sınırındadır.
        at(pos.y).map(|x| x.0).or_else(|| {
            let below = at(pos.y + 5.0).filter(|x| x.1 == crate::DiffKind::Removed);
            below.map(|x| x.0)
        })
    }

    /// Verilen satırlardan ekranda görünenlerin alt kenarı, metnin sol kenarında.
    pub fn below_lines(&self, lines: Range<usize>) -> Option<Pos2> {
        let f = &self.caches.frame;
        let last = f.rows.iter().rfind(|r| lines.contains(&r.row.line))?;
        Some(Pos2::new(f.text_left, last.y + self.caches.row_height()?))
    }

    pub(crate) fn mouse(&mut self, ui: &egui::Ui, s: &Snapshot, m: &Metrics, text: Rect, over: bool) {
        let presses: Vec<_> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::PointerButton {
                        pos,
                        button,
                        pressed: true,
                        modifiers,
                    } => Some((*pos, *button, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        if over {
            for (pos, button, mods) in presses {
                match button {
                    PointerButton::Primary => self.press(ui, s, m, text, pos, mods),
                    PointerButton::Secondary => {
                        let p = self.hit(s, m, text, pos).near;
                        let inside =
                            |x: &Selection| x.range().start <= p && p <= x.range().end && !x.is_empty();
                        if !self.selections.iter().any(inside) {
                            self.place(vec![Selection::caret(p)], vec![], 0);
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.state.mouse.drag.is_some() {
            self.drag(ui, s, m, text);
        }
    }

    fn unit_range(&self, s: &Snapshot, h: &Hit, unit: Unit) -> Range<usize> {
        match unit {
            Unit::Char => h.near..h.near,
            Unit::Word => nav::word_at(s, h.under),
            Unit::Line => h.row.lr.start..nav::next(s, h.row.lr.end),
        }
    }

    fn press(
        &mut self,
        ui: &egui::Ui,
        s: &Snapshot,
        m: &Metrics,
        text: Rect,
        pos: Pos2,
        mods: egui::Modifiers,
    ) {
        let now = ui.input(|i| i.time);
        let n = match self.state.mouse.last {
            Some((t, p, n)) if now - t < 0.4 && p.distance(pos) < 5.0 => n % 3 + 1,
            _ => 1,
        };
        self.state.mouse.last = Some((now, pos, n));
        if self.state.ime.take().is_some() {
            ui.memory_mut(|mem| mem.interrupt_ime());
        }
        if let Some(line) = self.fold_at(pos) {
            self.state.mouse.last = None;
            self.toggle_fold(s, line);
            return;
        }
        if let Some(line) = self.change_at(pos) {
            self.state.mouse.last = None;
            self.state.mouse.change = Some(line);
            return;
        }
        let h = self.hit(s, m, text, pos);
        let ctrl = mods.ctrl || mods.command;
        if mods.alt && !ctrl {
            self.state.mouse.drag = Some(Drag::Column { pos: h.near, x: h.x });
            self.place(vec![Selection::caret(h.near)], vec![], 0);
            return;
        }
        let unit = match n {
            _ if pos.x < text.left() => Unit::Line,
            1 => Unit::Char,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        let mut keep = vec![];
        let mut anchor = self.unit_range(s, &h, unit);
        if mods.shift {
            let a = self.primary().anchor;
            anchor = a..a;
        } else if ctrl {
            keep = self.selections.clone();
            if n > 1 {
                // Çift tıklama, ilk tıklamanın imlecini sözcüğe büyütür.
                keep.retain(|x| x.range().end < anchor.start || x.range().start > anchor.end);
            } else if let Some(i) = keep
                .iter()
                .position(|x| x.is_empty() && x.head == h.near)
                .filter(|_| keep.len() > 1)
            {
                keep.remove(i);
                let last = keep.len() - 1;
                self.place(keep, vec![], last);
                return;
            }
        }
        self.state.mouse.drag = Some(Drag::Text { anchor, unit, keep });
        self.drag_to(s, m, &h);
    }

    fn drag(&mut self, ui: &egui::Ui, s: &Snapshot, m: &Metrics, text: Rect) {
        let (pos, down, moved, dt) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.pointer.delta() != egui::Vec2::ZERO,
                i.stable_dt.min(0.1) as f64,
            )
        });
        let Some(pos) = pos else {
            self.state.mouse.drag = None;
            return;
        };
        // Dışarı taşan işaretçi uzaklığıyla orantılı hızda kaydırır.
        let beyond = |v: f32, lo: f32, hi: f32| ((v - hi).max(0.0) + (v - lo).min(0.0)) as f64;
        let dy = beyond(pos.y, text.top(), text.bottom());
        let dx = if pos.x < text.left() && self.state.scroll.x == 0.0 {
            0.0
        } else {
            beyond(pos.x, text.left(), text.right())
        };
        let scroll = down && (dx != 0.0 || dy != 0.0);
        if scroll {
            if dy != 0.0 {
                self.scroll_rows(s, m, dt * (dy * 0.6 + dy.signum() * 4.0));
            }
            if self.state.wrap.is_none() && dx != 0.0 {
                let max = (self.state.content_w - text.width() as f64).max(0.0);
                let x = self.state.scroll.x + dt * dx * 12.0;
                self.state.scroll.x = x.clamp(0.0, max.max(self.state.scroll.x));
            }
            ui.ctx().request_repaint();
        }
        if scroll || moved {
            let h = self.hit(s, m, text, pos);
            self.drag_to(s, m, &h);
        }
        if !down {
            self.state.mouse.drag = None;
        }
    }

    fn drag_to(&mut self, s: &Snapshot, m: &Metrics, h: &Hit) {
        match self.state.mouse.drag.clone() {
            Some(Drag::Text {
                anchor,
                unit,
                mut keep,
            }) => {
                let r = self.unit_range(s, h, unit);
                keep.push(if r.start < anchor.start {
                    Selection {
                        anchor: anchor.end,
                        head: r.start,
                    }
                } else {
                    Selection {
                        anchor: anchor.start,
                        head: r.end.max(anchor.end),
                    }
                });
                let last = keep.len() - 1;
                self.place(keep, vec![], last);
            }
            Some(Drag::Column { pos, x }) => self.column_select(s, m, pos, x, h),
            None => {}
        }
    }

    fn column_select(&mut self, s: &Snapshot, m: &Metrics, pos: usize, x: f64, h: &Hit) {
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let mut row = g.row_at(pos);
        let (lo, down) = (x.min(h.x), h.row.r.start >= row.r.start);
        let wide = (x - h.x).abs() > m.cell / 2.0;
        let mut sels = vec![];
        for _ in 0..MAX_COLUMN_ROWS {
            let (a, b) = (g.pos_at(&row, x), g.pos_at(&row, h.x));
            // Sütuna ulaşmayan kısa satırlar atlanır.
            if !wide || a != b || g.x_of(&row, a) >= lo - m.cell / 2.0 {
                sels.push(Selection { anchor: a, head: b });
            }
            if row.r.start == h.row.r.start {
                break;
            }
            let Some(n) = (if down { g.next_row(&row) } else { g.prev_row(&row) }) else {
                break;
            };
            row = n;
        }
        if sels.is_empty() {
            sels.push(Selection::caret(h.near));
        }
        let last = sels.len() - 1;
        self.place(sels, vec![], last);
    }
}
