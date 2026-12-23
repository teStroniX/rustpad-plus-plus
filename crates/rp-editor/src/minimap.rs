//! Minimap: yalnızca sığan satırların ilk baytlarını okur; ağ, konum değişmedikçe yeniden kurulmaz.
use crate::metrics::Metrics;
use crate::rows::RowMap;
use crate::{EditorTheme, EditorView, nav};
use egui::{Color32, Mesh, Rect, Sense, Shape, pos2, vec2};
use rp_text::Snapshot;
use std::sync::Arc;

pub const WIDTH: f32 = 90.0;
const PITCH: f32 = 2.0;
const COL: f32 = 0.9;

#[derive(PartialEq, Clone, Copy)]
struct Key {
    revision: u64,
    first: usize,
    lines: usize,
    rect: Rect,
    color: Color32,
    tab: usize,
    map: (usize, usize),
}

#[derive(Default)]
pub struct MinimapCache {
    key: Option<Key>,
    mesh: Arc<Mesh>,
    pub builds: usize,
}

/// Minimap'in gösterdiği ilk satır.
fn first_line(pos: f64, page: f64, total: f64, fit: f64) -> f64 {
    if total <= fit {
        0.0
    } else {
        (pos / (total - page).max(1.0)).clamp(0.0, 1.0) * (total - fit)
    }
}

/// `first_line`'ın tersi: görünüm kutusunun ortası `row` satırına gelecek konum.
fn pos_for(row: f64, page: f64, total: f64, fit: f64) -> f64 {
    let slope = if total <= fit {
        1.0
    } else {
        1.0 - (total - fit) / (total - page).max(1.0)
    };
    (row - page / 2.0) / slope.max(1e-12)
}

impl EditorView {
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn minimap(
        &mut self,
        ui: &egui::Ui,
        s: &Snapshot,
        m: &Metrics,
        rect: Rect,
        pos: f64,
        page: f64,
        t: &EditorTheme,
    ) {
        // Hizalama boşlukları minimap'te yer tutmaz.
        let map = RowMap {
            diff: None,
            hidden: self.caches.hidden.clone(),
        };
        let total = map.rows(nav::known_lines(s)) as f64;
        let fit = (rect.height() / PITCH).floor() as f64;
        let r = ui.interact(rect, self.state.id.egui().with("map"), Sense::click_and_drag());
        if r.is_pointer_button_down_on()
            && let Some(p) = r.interact_pointer_pos()
        {
            let row = ((p.y - rect.top()) / PITCH) as f64;
            self.scroll_to_line_pos(
                s,
                m,
                pos_for(row, page, total, fit).clamp(0.0, (total - page).max(0.0)),
            );
            ui.ctx().request_repaint();
        }
        let first = first_line(pos, page, total, fit);
        let key = Key {
            revision: s.revision(),
            first: first as usize,
            lines: (total as usize - first as usize).min(fit as usize + 1),
            rect,
            color: t.foreground.gamma_multiply(0.4),
            tab: m.tab,
            map: map.id(),
        };
        let c = &mut self.caches.minimap;
        if c.key != Some(key) {
            c.mesh = Arc::new(build(s, &key, &map));
            c.key = Some(key);
            c.builds += 1;
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.background);
        if let Some(d) = &self.diff {
            for (r, k) in d.marks_in(key.first..key.first + key.lines) {
                let y = |l: usize| rect.top() + (l - key.first) as f32 * PITCH;
                let band = Rect::from_x_y_ranges(rect.x_range(), y(r.start)..=y(r.end));
                p.rect_filled(band, 0.0, t.diff.ticks[k as usize].gamma_multiply(0.6));
            }
        }
        p.add(Shape::Mesh(c.mesh.clone()));
        let y = rect.top() + (pos - first) as f32 * PITCH;
        let view = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), page as f32 * PITCH));
        let hot = if r.hovered() || r.dragged() { 0.16 } else { 0.09 };
        p.rect_filled(view, 0.0, t.foreground.gamma_multiply(hot));
    }
}

fn build(s: &Snapshot, k: &Key, map: &RowMap) -> Mesh {
    let mut mesh = Mesh::default();
    let max = (k.rect.width() / COL) as usize;
    for i in 0..k.lines {
        let r = nav::line_range(s, map.line_at(k.first + i));
        let buf = s.read(r.start..r.end.min(r.start + max));
        let y = k.rect.top() + i as f32 * PITCH;
        let (mut col, mut start) = (0, None);
        let mut flush = |start: &mut Option<usize>, col: usize| {
            if let Some(a) = start.take() {
                let x = |c: usize| k.rect.left() + 2.0 + c.min(max) as f32 * COL;
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(x(a), y), pos2(x(col), y + PITCH * 0.7)),
                    k.color,
                );
            }
        };
        for b in buf {
            match b {
                b' ' | b'\t' => {
                    flush(&mut start, col);
                    col += if b == b'\t' { k.tab - col % k.tab } else { 1 };
                }
                // UTF-8 devam baytı.
                0x80..=0xbf => {}
                _ => {
                    start.get_or_insert(col);
                    col += 1;
                }
            }
        }
        flush(&mut start, col);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_is_the_inverse_of_scrolling() {
        for (total, page, fit) in [(100.0, 40.0, 300.0), (5000.0, 50.0, 300.0), (1e8, 50.0, 300.0)] {
            for f in [0.0, 0.3, 1.0] {
                let pos = f * (total - page);
                let row = pos - first_line(pos, page, total, fit) + page / 2.0;
                assert!(
                    (pos_for(row, page, total, fit) - pos).abs() < total * 1e-6,
                    "{total} {f}"
                );
            }
        }
    }
}
