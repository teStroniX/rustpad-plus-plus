//! Çok uzun satırlar için seyrek sütun denetim noktaları.
//! Yalnızca gereken yere kadar, kare başına bütçeyle taranır; ötesi "bayt = sütun" diye tahmin edilir.
use crate::mapping::{Change, Mapper};
use crate::nav;
use crate::unit::MAX_UNIT;
use rp_text::Snapshot;
use std::collections::HashMap;
use std::ops::{ControlFlow, Range};

const STEP: usize = 1024;
const READ: usize = 64 * 1024;
const MAX_LINES: usize = 256;
/// Kare başına tarama maliyeti sınırı (ASCII için bayt; diğerleri daha pahalı sayılır).
pub const FRAME_BUDGET: usize = 32 << 20;

#[derive(Clone)]
struct Line {
    len: usize,
    /// (satır başına göre bayt, sütun); sonuncusu taramanın ulaştığı yerdir.
    marks: Vec<(usize, u64)>,
    used: u64,
}

#[derive(Clone, Default)]
pub struct Columns {
    lines: HashMap<usize, Line>,
    tab: usize,
    tick: u64,
    pub budget: usize,
    /// Bu karede taranan bayt (test sayacı).
    pub scanned: usize,
    /// Bütçe yetmedi; sonraki karede devam edilmeli.
    pub starved: bool,
}

fn plain(b: &[u8]) -> bool {
    b.iter().fold(true, |ok, x| ok & (0x20..0x7f).contains(x))
}

impl Columns {
    pub fn begin_frame(&mut self, tab: usize) {
        if self.tab != tab {
            self.lines.clear();
            self.tab = tab;
        }
        self.tick += 1;
        self.budget = FRAME_BUDGET;
        self.scanned = 0;
        self.starved = false;
        if self.lines.len() > MAX_LINES {
            let t = self.tick;
            self.lines.retain(|_, l| l.used + 2 >= t);
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    pub fn edited<E: Change>(&mut self, m: &Mapper<E>) {
        let old = std::mem::take(&mut self.lines);
        for (start, mut l) in old {
            if let Some(e) = m.touching(&(start..start + l.len)) {
                if e < start {
                    continue;
                }
                let keep = (e - start).saturating_sub(MAX_UNIT);
                l.marks.retain(|k| k.0 <= keep);
            }
            self.lines.insert(m.map(start, false), l);
        }
    }

    fn line(&mut self, r: &Range<usize>) -> &mut Line {
        let tick = self.tick;
        let l = self.lines.entry(r.start).or_insert_with(|| Line {
            len: r.len(),
            marks: vec![(0, 0)],
            used: tick,
        });
        l.used = tick;
        if l.len != r.len() {
            l.len = r.len();
            l.marks.retain(|m| m.0 == 0 || m.0 + MAX_UNIT < r.len());
        }
        l
    }

    /// Satırı `done(bayt, sütun)` sağlanana, satır veya bütçe bitene dek tarar.
    pub fn scan_until(&mut self, s: &Snapshot, r: &Range<usize>, done: impl Fn(usize, u64) -> bool) {
        let (mut budget, tab, mut scanned) = (self.budget, self.tab.max(1), 0);
        let l = self.line(r);
        let (mut rel, mut col) = *l.marks.last().expect("ilk işaret");
        let mut buf = Vec::new();
        let mut base = rel;
        while rel < r.len() && !done(rel, col) && budget > 0 {
            if buf.is_empty() || (rel - base + STEP + MAX_UNIT > buf.len() && base + buf.len() < r.len()) {
                base = rel;
                buf = s.read(r.start + rel..(r.start + rel + READ).min(r.end));
            }
            let at = rel - base;
            let end = (at + STEP).min(buf.len());
            let block = &buf[at..end];
            if plain(block) && buf.get(end).is_none_or(|b| *b < 0x80) {
                rel += block.len();
                col += block.len() as u64;
                budget = budget.saturating_sub(block.len());
                scanned += block.len();
            } else {
                let mut i = at;
                while i < end {
                    let u = crate::unit::unit_at(&buf[i..]);
                    col += u.cols_at(col, tab);
                    i += u.len;
                }
                rel = base + i;
                budget = budget.saturating_sub((i - at) * 16);
                scanned += i - at;
            }
            l.marks.push((rel, col));
        }
        let starved = rel < r.len() && !done(rel, col);
        self.budget = budget;
        self.scanned += scanned;
        self.starved |= starved;
    }

    /// Bayt konumunun sütunu (taranmayan yerde tahmin).
    pub fn col_of(&self, s: &Snapshot, r: &Range<usize>, rel: usize) -> u64 {
        let Some(l) = self.lines.get(&r.start) else {
            return rel as u64;
        };
        let i = l.marks.partition_point(|m| m.0 <= rel) - 1;
        let (b, c) = l.marks[i];
        if i + 1 == l.marks.len() {
            return c + (rel - b) as u64;
        }
        nav::cols(s, r.start + b..r.start + rel, c, self.tab.max(1))
    }

    pub fn is_scanned(&self, r: &Range<usize>, rel: usize) -> bool {
        self.lines
            .get(&r.start)
            .and_then(|l| l.marks.last())
            .is_some_and(|m| m.0 >= rel)
    }

    /// `col` sütununu içeren parçanın (bayt, sütun) başlangıcı.
    pub fn byte_of(&self, s: &Snapshot, r: &Range<usize>, col: u64) -> (usize, u64) {
        let (b, c, last) = match self.lines.get(&r.start) {
            Some(l) => {
                let i = l.marks.partition_point(|m| m.1 <= col) - 1;
                (l.marks[i].0, l.marks[i].1, i + 1 == l.marks.len())
            }
            None => (0, 0, true),
        };
        if last {
            let want = b.saturating_add((col - c) as usize).min(r.len());
            let at = nav::floor(s, r, r.start + want) - r.start;
            return (at, c + (at - b) as u64);
        }
        let mut cc = c;
        let end = scan_to_col(s, r.start + b..r.end, &mut cc, col, self.tab.max(1));
        (end - r.start, cc)
    }

    /// Satırın toplam sütunu (gerekirse tahmin).
    pub fn total(&self, r: &Range<usize>) -> u64 {
        match self.lines.get(&r.start).and_then(|l| l.marks.last()) {
            Some((b, c)) => c + r.len().saturating_sub(*b) as u64,
            None => r.len() as u64,
        }
    }
}

fn scan_to_col(s: &Snapshot, range: Range<usize>, at: &mut u64, col: u64, tab: usize) -> usize {
    nav::scan(s, range, |_, u, _| {
        let w = u.cols_at(*at, tab);
        if *at + w > col {
            return ControlFlow::Break(());
        }
        *at += w;
        ControlFlow::Continue(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::{Buffer, Edit};

    #[test]
    fn matches_direct_count_and_survives_edits() {
        let mut t = String::new();
        for i in 0..3000 {
            t += if i % 7 == 0 { "çok\t漢字 " } else { "abcdefgh " };
        }
        let mut b = Buffer::from_bytes(t.clone().into_bytes());
        let mut c = Columns::default();
        c.begin_frame(4);
        let check = |c: &Columns, s: &Snapshot| {
            let r = 0..s.len();
            for p in (0..s.len()).step_by(977) {
                let p = nav::floor(s, &r, p);
                let col = nav::cols(s, 0..p, 0, 4);
                assert_eq!(c.col_of(s, &r, p), col);
                assert_eq!(c.byte_of(s, &r, col), (p, col));
            }
        };
        let s = b.snapshot();
        c.scan_until(&s, &(0..s.len()), |_, _| false);
        assert!(!c.starved);
        check(&c, &s);
        let edits = [Edit {
            range: 9000..9000,
            insert: "\tü".into(),
        }];
        b.edit(&edits, &[], &[], false).unwrap();
        c.edited(&Mapper::new(&edits));
        let s = b.snapshot();
        c.begin_frame(4);
        c.scan_until(&s, &(0..s.len()), |_, _| false);
        assert!(c.scanned < s.len() - 8000, "baştan tarandı");
        check(&c, &s);
    }

    #[test]
    fn budget_is_respected() {
        let s = Buffer::from_bytes(vec![b'a'; 40 << 20]).snapshot();
        let mut c = Columns::default();
        c.begin_frame(4);
        c.scan_until(&s, &(0..s.len()), |_, _| false);
        assert!(c.starved && c.scanned <= FRAME_BUDGET + STEP);
        assert_eq!(c.col_of(&s, &(0..s.len()), 39 << 20), 39 << 20);
        c.begin_frame(4);
        c.scan_until(&s, &(0..s.len()), |_, _| false);
        assert!(!c.starved && c.is_scanned(&(0..s.len()), s.len()));
    }
}
