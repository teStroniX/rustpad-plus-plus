//! Görsel satırlar: sözcük kaydırma, satır adımlama, bayt ↔ x dönüşümü.
use crate::columns::Columns;
use crate::metrics::Metrics;
use crate::nav;
use crate::rows::Hidden;
use crate::unit::{Kind, decode};
use rp_text::Snapshot;
use std::collections::HashMap;
use std::ops::{ControlFlow, Range};
use std::sync::Arc;

/// Kaydırma bu boyda bloklarda yeniden başlar; dev satırda uzak konuma baştan saymadan gidilir.
const BLOCK: usize = 16 * 1024;
/// Bu uzunluğa kadar satırın tamamı yerleştirilir.
const SHORT_MONO: usize = 1024;
const SHORT_FLOW: usize = 4096;
/// Sekme kaydırırken tek tek adımlanacak en fazla görsel satır.
const MAX_STEPS: i64 = 4000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    /// Mantıksal satırın içeriği.
    pub lr: Range<usize>,
    /// Görsel satır.
    pub r: Range<usize>,
}

impl Row {
    pub fn is_first(&self) -> bool {
        self.r.start == self.lr.start
    }
    pub fn is_last(&self) -> bool {
        self.r.end == self.lr.end
    }
}

/// (satır başı, satır sonu, blok). İndeks sürerken satır sonu değişebilir.
type WrapKey = (usize, usize, usize);

#[derive(Clone, Default)]
pub struct WrapCache {
    key: (u64, u64),
    rows: HashMap<WrapKey, Arc<Vec<u32>>>,
}

pub struct Geo<'a> {
    pub s: &'a Snapshot,
    pub m: &'a Metrics,
    /// Kaydırma genişliği; `None` ise kaydırma kapalı.
    pub wrap: Option<f64>,
    pub cols: &'a mut Columns,
    pub wraps: &'a mut WrapCache,
    pub hidden: Option<&'a Hidden>,
}

/// Yatayda görünen dilim.
pub struct Slice {
    pub r: Range<usize>,
    pub x: f64,
    pub col: u64,
    pub grid: bool,
}

impl Geo<'_> {
    pub fn lines(&self) -> usize {
        nav::known_lines(self.s)
    }

    /// Görünen satır sayısı.
    pub fn rows(&self) -> usize {
        let n = self.lines();
        self.hidden.map_or(n, |h| h.rows(n)).max(1)
    }

    /// Satırın görünenler içindeki sırası.
    pub fn index_of(&self, line: usize) -> usize {
        self.hidden.map_or(line, |h| h.row_of(line))
    }

    /// `index`'inci görünen satır.
    pub fn line_at(&self, index: usize) -> usize {
        let last = self.lines() - 1;
        let line = self.hidden.map_or(index, |h| h.line_at(index)).min(last);
        self.shown(line)
    }

    fn shown(&self, line: usize) -> usize {
        self.hidden.map_or(line, |h| h.shown(line, self.lines()))
    }

    /// `pos`'un satırı; gizliyse yakınındaki görünür satırın başı.
    pub fn shown_row_at(&mut self, pos: usize) -> Row {
        let row = self.row_at(pos);
        match self.shown(row.line) {
            l if l == row.line => row,
            l => self.line_row(l),
        }
    }

    pub fn line_row(&mut self, line: usize) -> Row {
        let lr = nav::line_range(self.s, line);
        self.row_in(line, lr.clone(), lr.start)
    }

    pub fn row_at(&mut self, pos: usize) -> Row {
        let (line, lr) = nav::line_at(self.s, pos);
        self.row_in(line, lr, pos)
    }

    fn row_in(&mut self, line: usize, lr: Range<usize>, pos: usize) -> Row {
        if self.wrap.is_none() || lr.is_empty() {
            return Row {
                line,
                r: lr.clone(),
                lr,
            };
        }
        let pos = pos.clamp(lr.start, lr.end);
        let mut k = (pos - lr.start).min(lr.len() - 1) / BLOCK;
        // Blok başı aşağı yuvarlandığı için konum bir sonraki bloğun başında olabilir.
        if pos >= self.block_start(&lr, k + 1) && pos < lr.end {
            k += 1;
        }
        let base = self.block_start(&lr, k);
        let rows = self.block_rows(&lr, k);
        let i = rows.partition_point(|o| base + *o as usize <= pos).max(1) - 1;
        self.make(line, lr, k, i, &rows)
    }

    fn make(&self, line: usize, lr: Range<usize>, k: usize, i: usize, rows: &[u32]) -> Row {
        let base = self.block_start(&lr, k);
        let end = match rows.get(i + 1) {
            Some(o) => base + *o as usize,
            None => self.block_start(&lr, k + 1),
        };
        Row {
            line,
            r: base + rows[i] as usize..end,
            lr,
        }
    }

    fn block_start(&self, lr: &Range<usize>, k: usize) -> usize {
        nav::floor(self.s, lr, lr.start.saturating_add(k * BLOCK))
    }

    fn block_rows(&mut self, lr: &Range<usize>, k: usize) -> Arc<Vec<u32>> {
        let width = self.wrap.unwrap_or(f64::INFINITY);
        let key = (self.s.revision(), width.to_bits());
        if self.wraps.key != key || self.wraps.rows.len() > 8192 {
            self.wraps.rows.clear();
            self.wraps.key = key;
        }
        if let Some(r) = self.wraps.rows.get(&(lr.start, lr.end, k)) {
            return r.clone();
        }
        let r = self.block_start(lr, k)..self.block_start(lr, k + 1);
        let rows = Arc::new(wrap_rows(self.s, r, self.m, width));
        self.wraps.rows.insert((lr.start, lr.end, k), rows.clone());
        rows
    }

    pub fn next_row(&mut self, row: &Row) -> Option<Row> {
        if row.is_last() {
            let next = row.line + 1;
            let next = self.hidden.and_then(|h| h.around(next)).map_or(next, |r| r.end);
            return (next < self.lines()).then(|| self.line_row(next));
        }
        Some(self.row_in(row.line, row.lr.clone(), row.r.end))
    }

    pub fn prev_row(&mut self, row: &Row) -> Option<Row> {
        if row.is_first() {
            let line = row.line.checked_sub(1)?;
            let line = match self.hidden.and_then(|h| h.around(line)) {
                Some(r) => r.start.checked_sub(1)?,
                None => line,
            };
            let lr = nav::line_range(self.s, line);
            let end = lr.end;
            return Some(self.row_in(line, lr, end));
        }
        let p = nav::floor(self.s, &row.lr, row.r.start - 1);
        Some(self.row_in(row.line, row.lr.clone(), p))
    }

    /// `n` görsel satır ilerler; (varılan satır, gerçek adım).
    pub fn step(&mut self, row: Row, n: i64) -> (Row, i64) {
        if self.wrap.is_none() || n.abs() > MAX_STEPS {
            let last = self.rows() as i64 - 1;
            let from = self.index_of(row.line) as i64;
            let to = from.saturating_add(n).clamp(0, last);
            let line = self.line_at(to as usize);
            return (self.line_row(line), to - from);
        }
        let (mut row, mut done) = (row, 0);
        while done != n {
            let nx = if n > 0 {
                self.next_row(&row)
            } else {
                self.prev_row(&row)
            };
            let Some(nx) = nx else { break };
            row = nx;
            done += n.signum();
        }
        (row, done)
    }

    /// Satır, sütun indeksiyle mi (dev satır) işleniyor?
    pub fn is_long(&self, row: &Row) -> bool {
        self.wrap.is_none() && row.r.len() > if self.m.mono { SHORT_MONO } else { SHORT_FLOW }
    }

    pub fn x_of(&mut self, row: &Row, pos: usize) -> f64 {
        let pos = pos.clamp(row.r.start, row.r.end);
        if self.is_long(row) {
            let rel = pos - row.r.start;
            self.cols.scan_until(self.s, &row.r, |b, _| b >= rel);
            return self.cols.col_of(self.s, &row.r, rel) as f64 * self.m.cell;
        }
        let (mut x, m) = (0.0, self.m);
        nav::scan(self.s, row.r.start..pos, |_, u, b| {
            x += m.width(m.mono, x, &u, b);
            ControlFlow::Continue(())
        });
        x
    }

    /// Satırdaki en yakın imleç konumu. Kaydırılan satırda son konum sonraki satıra taşmaz.
    pub fn pos_at(&mut self, row: &Row, x: f64) -> usize {
        let x = x.max(0.0);
        let p = if self.is_long(row) {
            let col = (x / self.m.cell).min(1e15) as u64;
            self.cols.scan_until(self.s, &row.r, |_, c| c > col);
            let (b, c) = self.cols.byte_of(self.s, &row.r, col);
            let at = row.r.start + b;
            if at < row.r.end {
                let nx = nav::next(self.s, at);
                let c2 = self.cols.col_of(self.s, &row.r, nx - row.r.start);
                if x / self.m.cell - c as f64 > (c2 - c) as f64 / 2.0 {
                    nx
                } else {
                    at
                }
            } else {
                at
            }
        } else {
            let (mut at, m) = (0.0, self.m);
            nav::scan(self.s, row.r.clone(), |_, u, b| {
                let w = m.width(m.mono, at, &u, b);
                if x < at + w / 2.0 {
                    return ControlFlow::Break(());
                }
                at += w;
                ControlFlow::Continue(())
            })
        };
        self.clamp_to_row(row, p)
    }

    pub fn clamp_to_row(&self, row: &Row, p: usize) -> usize {
        if p >= row.r.end && !row.is_last() {
            nav::floor(self.s, &row.lr, row.r.end - 1).max(row.r.start)
        } else {
            p
        }
    }

    /// Yerleştirilecek görünür dilim.
    pub fn slice(&mut self, row: &Row, scroll_x: f64, view_w: f64) -> Slice {
        if !self.is_long(row) {
            return Slice {
                r: row.r.clone(),
                x: 0.0,
                col: 0,
                grid: self.m.mono,
            };
        }
        // Başlangıç 64 sütuna hizalanır; küçük kaydırmalarda önbellek tutar.
        let left = ((scroll_x / self.m.cell) as u64).saturating_sub(4) / 64 * 64;
        let right = left + (view_w / self.m.cell) as u64 + 72;
        self.cols.scan_until(self.s, &row.r, |_, c| c > right);
        let (b0, col) = self.cols.byte_of(self.s, &row.r, left);
        let (b1, _) = self.cols.byte_of(self.s, &row.r, right);
        Slice {
            r: row.r.start + b0..row.r.start + b1.max(b0),
            x: col as f64 * self.m.cell,
            col,
            grid: true,
        }
    }
}

fn is_break_after(kind: Kind, b: &[u8]) -> bool {
    match kind {
        Kind::Space | Kind::Tab => true,
        Kind::Text => match decode(b) {
            Some('-' | ',' | ';' | '/' | '|') => true,
            Some(c) => matches!(c as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xff00..=0xff60),
            None => false,
        },
        _ => false,
    }
}

/// Bloktaki görsel satır başları (blok başına göre).
fn wrap_rows(s: &Snapshot, r: Range<usize>, m: &Metrics, width: f64) -> Vec<u32> {
    let base = r.start;
    let mut rows = vec![0u32];
    // `x`: satırdaki konum, `brk`: son bölünebilir yer ve oradaki x.
    let (mut x, mut start) = (0.0, base);
    let mut brk: Option<(usize, f64)> = None;
    let mut force = false;
    nav::scan(s, r, |p, u, b| {
        let mut w = m.width(m.mono, x, &u, b);
        if force {
            rows.push((p - base) as u32);
            (x, start, brk, force) = (0.0, p, None, false);
            w = m.width(m.mono, x, &u, b);
        } else if x + w > width + 0.01 && p > start {
            if matches!(u.kind, Kind::Space | Kind::Tab) {
                // Tek boşluk kenardan taşabilir; sonraki parça yeni satıra geçer.
                force = true;
                return ControlFlow::Continue(());
            }
            let (at, bx) = brk.filter(|k| k.0 > start).unwrap_or((p, x));
            rows.push((at - base) as u32);
            (x, start, brk) = (x - bx, at, None);
            if x + w > width + 0.01 && p > start {
                rows.push((p - base) as u32);
                (x, start) = (0.0, p);
            }
            w = m.width(m.mono, x, &u, b);
        }
        x += w;
        if is_break_after(u.kind, b) {
            brk = Some((p + u.len, x));
        }
        ControlFlow::Continue(())
    });
    rows
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;
    use rp_text::Buffer;

    pub fn metrics(tab: usize) -> Metrics {
        Metrics::new(
            &egui::Context::default(),
            &egui::FontId::monospace(14.0),
            tab,
            (0, 1.0),
        )
    }

    fn with<R>(s: &Snapshot, m: &Metrics, wrap: Option<f64>, f: impl FnOnce(&mut Geo) -> R) -> R {
        let (mut cols, mut wraps) = (Columns::default(), WrapCache::default());
        cols.begin_frame(m.tab);
        f(&mut Geo {
            s,
            m,
            wrap: wrap.map(|c| c * m.cell),
            cols: &mut cols,
            wraps: &mut wraps,
            hidden: None,
        })
    }

    fn rows(t: &str, wrap: f64) -> Vec<String> {
        let s = Buffer::from_bytes(t.into()).snapshot();
        with(&s, &metrics(4), Some(wrap), |g| {
            let mut row = g.line_row(0);
            let mut out = vec![];
            loop {
                out.push(String::from_utf8_lossy(&s.read(row.r.clone())).into_owned());
                match g.next_row(&row) {
                    Some(r) => {
                        assert_eq!(g.prev_row(&r).as_ref(), Some(&row));
                        row = r;
                    }
                    None => return out,
                }
            }
        })
    }

    #[test]
    fn wrapping_table() {
        assert_eq!(rows("aaa bbb ccc", 8.0), ["aaa bbb ", "ccc"]);
        assert_eq!(rows("aaa bbb ccc", 7.0), ["aaa bbb ", "ccc"]);
        assert_eq!(rows("aaaaaaaaaa", 4.0), ["aaaa", "aaaa", "aa"]);
        assert_eq!(rows("漢字漢字", 5.0), ["漢字", "漢字"]);
        assert_eq!(rows("ab\n\ncd", 5.0), ["ab", "", "cd"]);
        assert_eq!(rows("a bbbbbbbb", 4.0), ["a ", "bbbb", "bbbb"]);
    }

    #[test]
    fn huge_line_wrap_is_local() {
        let s = Buffer::from_bytes("kelime ".repeat(1_000_000).into_bytes()).snapshot();
        with(&s, &metrics(4), Some(80.0), |g| {
            let row = g.row_at(5_000_000);
            assert!(row.r.contains(&5_000_000) && row.r.len() <= 81);
            let (r, n) = g.step(row, 50);
            assert_eq!(n, 50);
            assert!(r.r.start > 5_000_000);
            assert!(g.wraps.rows.len() < 4);
        });
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(60))]
        #[test]
        fn x_and_pos_round_trip(t in "[a-z \t漢é👍\n]{0,60}", wrap in prop::option::of(3.0f64..20.0)) {
            let s = Buffer::from_bytes(t.clone().into_bytes()).snapshot();
            with(&s, &metrics(4), wrap, |g| {
                let mut p = 0;
                loop {
                    let row = g.row_at(p);
                    assert!(row.r.start <= p && p <= row.r.end);
                    let x = g.x_of(&row, p);
                    assert_eq!(g.pos_at(&row, x), p, "{t:?} {p} {row:?}");
                    if p == s.len() { break }
                    p = nav::next(&s, p);
                }
            });
        }
    }
}
