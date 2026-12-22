//! Görünen satır diliminin yerleşimi: renkli galeyler ve imleç konumları.
use crate::metrics::Metrics;
use crate::unit::{Kind, Unit, label, units};
use egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};
use egui::{Color32, Galley};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

pub struct Seg {
    pub x: f32,
    pub galley: Arc<Galley>,
    job: LayoutJob,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub off: u32,
    pub x: f32,
    pub kind: Kind,
}

/// Konumlar dilimin başına göredir.
pub struct RowLayout {
    key: Key,
    pub segs: Vec<Seg>,
    /// Son öğe dilim sonunu gösteren nöbetçidir.
    pub cells: Vec<Cell>,
}

impl RowLayout {
    pub fn width(&self) -> f32 {
        self.cells.last().map_or(0.0, |c| c.x)
    }
    pub fn len(&self) -> usize {
        self.key.bytes.len()
    }
    pub fn x_of(&self, off: usize) -> f32 {
        let i = self.cells.partition_point(|c| c.off as usize <= off);
        self.cells[i.max(1) - 1].x
    }
    /// `x`'i içeren hücre.
    pub fn cell_at(&self, x: f32) -> usize {
        let i = self.cells.partition_point(|c| c.x <= x).max(1) - 1;
        i.min(self.cells.len().saturating_sub(2))
    }
    /// En yakın imleç konumu.
    pub fn hit(&self, x: f32) -> usize {
        let i = self.cell_at(x);
        let (a, b) = (&self.cells[i], self.cells.get(i + 1).unwrap_or(&self.cells[i]));
        (if x > (a.x + b.x) / 2.0 { b } else { a }).off as usize
    }
}

#[cfg(test)]
impl RowLayout {
    pub fn color_runs(&self) -> usize {
        self.key.colors.len()
    }
}

#[derive(Clone, PartialEq, Hash)]
struct Key {
    bytes: Vec<u8>,
    /// (bitiş, renk)
    colors: Vec<(usize, Color32)>,
    special: Color32,
    /// Izgarada dilim başının sekmeye göre sütunu; akışta `usize::MAX`.
    col: usize,
}

struct Entry {
    layout: Arc<RowLayout>,
    used: u64,
}

#[derive(Default)]
pub struct LayoutCache {
    map: HashMap<u64, Entry>,
    tick: u64,
    metrics: usize,
    pub builds: usize,
}

pub struct Request {
    pub bytes: Vec<u8>,
    pub colors: Vec<(usize, Color32)>,
    pub special: Color32,
    pub col: u64,
    pub grid: bool,
}

impl LayoutCache {
    pub fn begin_frame(&mut self, m: &Arc<Metrics>) {
        self.tick += 1;
        let id = Arc::as_ptr(m) as usize;
        if self.metrics != id {
            self.map.clear();
            self.metrics = id;
        }
        if self.map.len() > 512 {
            let t = self.tick;
            self.map.retain(|_, e| e.used + 2 >= t);
        }
    }

    pub fn get(&mut self, ctx: &egui::Context, m: &Metrics, q: Request) -> Arc<RowLayout> {
        let key = Key {
            col: if q.grid {
                (q.col % m.tab as u64) as usize
            } else {
                usize::MAX
            },
            bytes: q.bytes,
            colors: q.colors,
            special: q.special,
        };
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        let h = h.finish();
        if let Some(e) = self.map.get_mut(&h).filter(|e| e.layout.key == key) {
            // Galeyi egui'nin önbelleğinden tazeleriz: yazı atlası yenilenirse eskisi geçersizdir.
            let same = ctx.fonts_mut(|f| {
                e.layout
                    .segs
                    .iter()
                    .all(|s| Arc::ptr_eq(&s.galley, &f.layout_job(s.job.clone())))
            });
            if same {
                e.used = self.tick;
                return e.layout.clone();
            }
        }
        self.builds += 1;
        let layout = Arc::new(Builder::new(ctx, m, &key).build(key));
        self.map.insert(
            h,
            Entry {
                layout: layout.clone(),
                used: self.tick,
            },
        );
        layout
    }
}

struct Builder<'a> {
    ctx: &'a egui::Context,
    m: &'a Metrics,
    grid: bool,
    segs: Vec<Seg>,
    cells: Vec<Cell>,
    x: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Narrow,
    Wide,
    Tab,
    Mark,
}

fn group(u: &Unit) -> Group {
    match u.kind {
        Kind::Tab => Group::Tab,
        Kind::Raw(_) | Kind::Control(_) => Group::Mark,
        Kind::Text if u.cols == 2 => Group::Wide,
        _ => Group::Narrow,
    }
}

impl<'a> Builder<'a> {
    fn new(ctx: &'a egui::Context, m: &'a Metrics, key: &Key) -> Self {
        Self {
            ctx,
            m,
            grid: key.col != usize::MAX,
            segs: vec![],
            cells: vec![],
            x: 0.0,
        }
    }

    fn build(mut self, key: Key) -> RowLayout {
        let list: Vec<(usize, Unit)> = units(&key.bytes).collect();
        let origin = if self.grid {
            key.col as f64 * self.m.cell
        } else {
            0.0
        };
        let mut i = 0;
        while i < list.len() {
            let g = group(&list[i].1);
            let mut j = i + 1;
            while j < list.len() && group(&list[j].1) == g && matches!(g, Group::Narrow | Group::Wide) {
                j += 1;
            }
            match g {
                Group::Tab => {
                    let (off, u) = list[i];
                    self.push_cell(off, u.kind);
                    self.x += self.m.width(self.grid, origin + self.x, &u, b"\t");
                }
                Group::Mark => {
                    let (off, u) = list[i];
                    self.push_cell(off, u.kind);
                    let text = label(u.kind).unwrap_or_default();
                    let n = text.len();
                    let galley = self.shape(text, vec![(n, key.special)], 0.0);
                    self.x += if self.grid {
                        u.cols as f64 * self.m.cell
                    } else {
                        galley_width(&galley) as f64
                    };
                }
                _ => self.run(&key, &list[i..j]),
            }
            i = j;
        }
        self.push_cell(key.bytes.len(), Kind::Text);
        RowLayout {
            key,
            segs: self.segs,
            cells: self.cells,
        }
    }

    fn push_cell(&mut self, off: usize, kind: Kind) {
        self.cells.push(Cell {
            off: off as u32,
            x: self.x as f32,
            kind,
        });
    }

    /// Metni `self.x` konumunda şekillendirip ekler.
    fn shape(&mut self, text: String, colors: Vec<(usize, Color32)>, spacing: f32) -> Arc<Galley> {
        let mut job = LayoutJob {
            break_on_newline: false,
            keep_trailing_whitespace: true,
            ..Default::default()
        };
        let mut at = 0;
        for (end, color) in colors {
            // Renk sınırı bir karakterin ortasına düşebilir.
            let end = (end.min(text.len())..=text.len())
                .find(|e| text.is_char_boundary(*e))
                .unwrap_or(text.len());
            if end <= at {
                continue;
            }
            let mut format = TextFormat::simple(self.m.font.clone(), color);
            format.extra_letter_spacing = spacing;
            let mut sec = LayoutSection::new(ByteIndex(at)..ByteIndex(end), format);
            // Harf aralığı bölüm başına uygulanmaz; boşlukla tamamlanır.
            sec.leading_space = if at > 0 { spacing } else { 0.0 };
            job.sections.push(sec);
            at = end;
        }
        job.text = text;
        let galley = self.ctx.fonts_mut(|f| f.layout_job(job.clone()));
        self.segs.push(Seg {
            x: self.x as f32,
            galley: galley.clone(),
            job,
        });
        galley
    }

    fn run(&mut self, key: &Key, list: &[(usize, Unit)]) {
        let start = list[0].0;
        let end = list[list.len() - 1].0 + list[list.len() - 1].1.len;
        let Ok(text) = std::str::from_utf8(&key.bytes[start..end]) else {
            return;
        };
        let cell = self.m.cell;
        let spacing = match text.chars().next() {
            Some(c) if self.grid && list[0].1.cols == 2 => (2.0 * cell) as f32 - self.m.char_width(c),
            _ => 0.0,
        };
        let first_seg = self.segs.len();
        let x0 = self.x;
        let galley = self.shape(text.to_owned(), colors_in(key, start, end), spacing);
        let glyphs = galley
            .rows
            .first()
            .map(|r| r.glyphs.as_slice())
            .unwrap_or_default();
        if !self.grid {
            let mut ci = 0;
            for (off, u) in list {
                self.x = x0 + glyphs.get(ci).map_or(galley_width(&galley), |g| g.pos.x) as f64;
                self.push_cell(*off, u.kind);
                ci += text[off - start..off - start + u.len].chars().count();
            }
            self.x = x0 + galley_width(&galley) as f64;
            return;
        }
        // Izgara: gerçek konumlar hücreden saparsa (yedek yazı tipi) sapan parçalar tek tek yerleştirilir.
        let (mut ci, mut col, mut off_grid) = (0, 0, false);
        for (off, u) in list {
            let want = col as f64 * cell;
            off_grid |= glyphs
                .get(ci)
                .is_some_and(|g| (g.pos.x as f64 - want).abs() > 1.0);
            ci += text[off - start..off - start + u.len].chars().count();
            col += u.cols;
        }
        if off_grid && list.len() > 1 {
            self.segs.truncate(first_seg);
            let mut i = 0;
            while i < list.len() {
                let ascii = |k: usize| self.m.mono && key.bytes[list[k].0].is_ascii() && list[k].1.len == 1;
                let mut j = i + 1;
                while ascii(i) && j < list.len() && ascii(j) {
                    j += 1;
                }
                let (a, b) = (list[i].0, list[j - 1].0 + list[j - 1].1.len);
                let part = String::from_utf8_lossy(&key.bytes[a..b]).into_owned();
                let before: usize = list[..i].iter().map(|l| l.1.cols).sum();
                self.x = x0 + before as f64 * cell;
                self.shape(part, colors_in(key, a, b), 0.0);
                i = j;
            }
            self.x = x0;
        }
        for (off, u) in list {
            self.push_cell(*off, u.kind);
            self.x += u.cols as f64 * cell;
        }
    }
}

fn galley_width(g: &Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.glyphs.iter().map(|g| g.max_x()).reduce(f32::max))
        .unwrap_or(0.0)
}

/// `start..end` dilimindeki renkler, dilime göre.
fn colors_in(key: &Key, start: usize, end: usize) -> Vec<(usize, Color32)> {
    let i = key.colors.partition_point(|c| c.0 <= start);
    let mut out = vec![];
    for (e, c) in &key.colors[i..] {
        out.push(((*e).min(end) - start, *c));
        if *e >= end {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(ctx: &egui::Context, font: egui::FontId, t: &[u8]) -> (Arc<RowLayout>, Arc<Metrics>) {
        let m = Arc::new(Metrics::new(ctx, &font, 4, (0, 1.0)));
        let mut c = LayoutCache::default();
        c.begin_frame(&m);
        let q = || Request {
            bytes: t.to_vec(),
            colors: vec![(t.len() / 2, Color32::RED), (t.len(), Color32::BLUE)],
            special: Color32::GRAY,
            col: 0,
            grid: m.mono,
        };
        let a = c.get(ctx, &m, q());
        assert!(Arc::ptr_eq(&a, &c.get(ctx, &m, q())), "önbellek");
        (a, m)
    }

    #[test]
    fn mono_cells_follow_the_grid() {
        let ctx = egui::Context::default();
        let t = "a\tçb→\u{fffd}e\u{301} x".as_bytes();
        let (l, m) = lay(&ctx, egui::FontId::monospace(14.0), &[t, b"\xff\0"].concat());
        assert!(m.mono);
        let cols: Vec<i32> = l
            .cells
            .iter()
            .map(|c| (c.x as f64 / m.cell).round() as i32)
            .collect();
        assert_eq!(cols, [0, 1, 4, 5, 6, 7, 8, 9, 10, 11, 14, 17]);
        for w in l.cells.windows(2) {
            assert_eq!(l.hit((w[0].x + w[1].x) / 2.0 - 0.1), w[0].off as usize);
            assert_eq!(l.x_of(w[0].off as usize), w[0].x);
        }
        assert_eq!(l.hit(1e9), l.len());
    }

    #[test]
    fn proportional_uses_glyph_positions() {
        let ctx = egui::Context::default();
        let (l, m) = lay(&ctx, egui::FontId::proportional(14.0), "iiWW\tx".as_bytes());
        assert!(!m.mono);
        let x: Vec<f32> = l.cells.iter().map(|c| c.x).collect();
        assert!(x[1] - x[0] < (x[3] - x[2]) * 0.6);
        assert!((x[5] as f64 - m.tab_stop(x[4] as f64)).abs() < 0.01);
    }

    #[test]
    fn empty() {
        let (l, _) = lay(&egui::Context::default(), egui::FontId::monospace(14.0), b"");
        assert_eq!((l.width(), l.hit(5.0), l.cells.len()), (0.0, 0, 1));
    }
}
