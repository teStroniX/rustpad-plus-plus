//! Karşılaştırma görünümü: fark renkleri ve iki belgeyi hizalayan boş satırlar.
//! İki görünüm ortak bir satır numarası kullanır: belge satırı + üstündeki boş satırlar.
use crate::EditorView;
use crate::nav;
use rp_text::Snapshot;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Added,
    Removed,
    Changed,
}

/// `line`'dan önce boş satırlar; `upto` bu boşluk dahil toplam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gap {
    line: usize,
    upto: usize,
}

/// Bir görünümün fark katmanı. Tüm listeler satıra göre sıralı eklenmelidir.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffLayer {
    pub(crate) lines: Vec<(Range<usize>, DiffKind)>,
    gaps: Vec<Gap>,
    /// Değişen satırların içindeki farklar: satır ve satır başına göre bayt aralığı.
    pub(crate) inner: Vec<(usize, Range<usize>)>,
}

impl DiffLayer {
    pub fn mark(&mut self, lines: Range<usize>, kind: DiffKind) {
        if !lines.is_empty() {
            self.lines.push((lines, kind));
        }
    }
    /// `line`'dan önce `rows` boş satır; `line` satır sayısına eşitse belgenin sonunda.
    pub fn gap(&mut self, line: usize, rows: usize) {
        if rows > 0 {
            let upto = self.extra() + rows;
            self.gaps.push(Gap { line, upto });
        }
    }
    pub fn set_inner(&mut self, inner: Vec<(usize, Range<usize>)>) {
        self.inner = inner;
    }
    /// `at`'ten sonraki her şeyi kaydırır: yeni sonuç gelene dek renkler satırlarında kalır.
    pub fn shift(&mut self, at: usize, delta: isize) {
        let to = |l: usize| {
            if l > at {
                l.saturating_add_signed(delta).max(at)
            } else {
                l
            }
        };
        for (r, _) in &mut self.lines {
            *r = to(r.start)..to(r.end);
        }
        self.gaps.iter_mut().for_each(|g| g.line = to(g.line));
        self.inner.iter_mut().for_each(|w| w.0 = to(w.0));
    }

    /// Belgeye eklenen toplam boş satır.
    fn extra(&self) -> usize {
        self.gaps.last().map_or(0, |g| g.upto)
    }
    fn above(&self, line: usize) -> usize {
        let i = self.gaps.partition_point(|g| g.line <= line);
        i.checked_sub(1).map_or(0, |i| self.gaps[i].upto)
    }
    pub(crate) fn row_of(&self, line: usize) -> usize {
        line + self.above(line)
    }
    /// Satırın hemen üstündeki boş satırlar.
    pub(crate) fn gap_at(&self, line: usize) -> usize {
        self.above(line) - line.checked_sub(1).map_or(0, |l| self.above(l))
    }
    /// Ortak satırdaki belge satırı; boş satırda altındaki satır.
    pub(crate) fn line_at(&self, row: usize) -> usize {
        let i = self.gaps.partition_point(|g| g.line + g.upto <= row);
        let upto = i.checked_sub(1).map_or(0, |i| self.gaps[i].upto);
        let line = row - upto;
        self.gaps.get(i).map_or(line, |g| line.min(g.line))
    }
    pub(crate) fn rows(&self, lines: usize) -> usize {
        lines + self.extra()
    }
    /// İşaretli satırlar, sırayla.
    pub fn marks(&self) -> impl Iterator<Item = &(Range<usize>, DiffKind)> {
        self.lines.iter()
    }
    pub(crate) fn kind_of(&self, line: usize) -> Option<DiffKind> {
        let i = self.lines.partition_point(|l| l.0.end <= line);
        self.lines.get(i).filter(|l| l.0.start <= line).map(|l| l.1)
    }
    /// `lines` içindeki farklar.
    pub(crate) fn marks_in(&self, lines: Range<usize>) -> impl Iterator<Item = (Range<usize>, DiffKind)> {
        let i = self.lines.partition_point(|l| l.0.end <= lines.start);
        self.lines[i..]
            .iter()
            .take_while(move |l| l.0.start < lines.end)
            .map(move |(r, k)| (r.start.max(lines.start)..r.end.min(lines.end), *k))
    }
    pub(crate) fn inner_of(&self, line: usize) -> impl Iterator<Item = &Range<usize>> {
        let i = self.inner.partition_point(|w| w.0 < line);
        self.inner[i..]
            .iter()
            .take_while(move |w| w.0 == line)
            .map(|w| &w.1)
    }
}

impl EditorView {
    /// Kaydedilmiş bir sürüme göre değişen satırlar; yalnızca kenarda ve kaydırma çubuğunda
    /// gösterilir. `Removed`, satırın hemen üstünde silinmiş satırlar olduğunu anlatır.
    pub fn set_changes(&mut self, d: Option<Arc<DiffLayer>>) {
        self.changes = d;
    }

    /// Fark katmanını ayarlar. Satırlar hizalı kalsın diye sözcük kaydırma kapalı olmalıdır.
    pub fn set_diff(&mut self, d: Option<Arc<DiffLayer>>) {
        if d.is_none() && self.diff.is_some() {
            let sc = &mut self.state.scroll;
            sc.frac = sc.frac.clamp(0.0, 0.999);
            self.state.pair_rows = None;
        }
        self.diff = d;
    }

    /// Satıra gider; üstünde karşı taraftaki satırların boşluğu varsa onun başını gösterir.
    pub fn go_to_diff(&mut self, buffer: &rp_text::Buffer, line: usize) {
        self.go_to_line(buffer, line);
        if self.state.reveal.is_some() {
            self.state.reveal = Some(crate::state::Reveal::Gap);
        }
    }

    /// Yalnızca kaydırma kapalıyken geçerli olan katman.
    pub(crate) fn aligned(&self) -> Option<Arc<DiffLayer>> {
        self.diff.clone().filter(|_| self.state.wrap.is_none())
    }

    /// Görünümün üst kenarı, ortak satır biriminde.
    pub(crate) fn top_row(&self, s: &Snapshot, d: &DiffLayer) -> f64 {
        d.row_of(nav::line_at(s, self.state.scroll.top).0) as f64 + self.state.scroll.frac
    }

    /// `frac`, satırın üstündeki boşluktayken eksi, belge sonundaki boşluktayken 1'den büyüktür.
    pub(crate) fn set_top_row(&mut self, s: &Snapshot, d: &DiffLayer, row: f64) {
        let lines = nav::known_lines(s);
        // İki görünümün boyu farklı olabilir; sınır ikisinde aynı olmalıdır.
        let page = self
            .state
            .pair_rows
            .map_or(self.state.page, |p| p.min(self.state.page));
        let row = row.min(d.rows(lines) as f64 - page).max(0.0);
        let line = d.line_at(row as usize).min(lines - 1);
        self.state.scroll.top = nav::line_range(s, line).start;
        self.state.scroll.frac = row - d.row_of(line) as f64;
    }
}

/// İki görünümü aynı satırda tutar. `last` son ortak konumdur; ondan ayrılan görünüm diğerini
/// peşinden götürür, ikisi de ayrıldıysa `lead` belirler. Konum değiştiyse `true`.
pub fn sync_scroll(
    views: [(&mut EditorView, &Snapshot); 2],
    lead: usize,
    last: &mut Option<(f64, f64)>,
) -> bool {
    let [(a, sa), (b, sb)] = views;
    let (Some(da), Some(db)) = (a.aligned(), b.aligned()) else {
        *last = None;
        return false;
    };
    let (pa, pb) = (a.state.page, b.state.page);
    (a.state.pair_rows, b.state.pair_rows) = (Some(pb), Some(pa));
    let at = [
        (a.top_row(sa, &da), a.state.scroll.x),
        (b.top_row(sb, &db), b.state.scroll.x),
    ];
    let near = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < 1e-6 && (p.1 - q.1).abs() < 1e-3;
    if near(at[0], at[1]) {
        *last = Some(at[0]);
        return false;
    }
    let moved = |i: usize| last.is_none_or(|l| !near(at[i], l));
    let lead = if moved(lead) { lead } else { 1 - lead };
    let to = at[lead];
    let (v, s, d) = if lead == 0 { (b, sb, db) } else { (a, sa, da) };
    v.set_top_row(s, &d, to.0);
    v.state.scroll.x = to.1;
    v.state.reveal = None;
    *last = Some(to);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn rows_and_lines_are_inverse() {
        let mut d = DiffLayer::default();
        d.gap(2, 3);
        d.gap(5, 1);
        // Satır:     0  1  -  -  -  2  3  4  -  5  6
        // Ortak:     0  1  2  3  4  5  6  7  8  9  10
        let lines: Vec<_> = (0..11).map(|r| d.line_at(r)).collect();
        assert_eq!(lines, [0, 1, 2, 2, 2, 2, 3, 4, 5, 5, 6]);
        assert_eq!([0, 1, 2, 4, 5, 6].map(|l| d.row_of(l)), [0, 1, 5, 7, 9, 10]);
        assert_eq!([0, 2, 3, 5].map(|l| d.gap_at(l)), [0, 3, 0, 1]);
        assert_eq!(d.rows(7), 11);
    }

    proptest! {
        #[test]
        fn row_mapping_holds(gaps in proptest::collection::btree_map(0usize..30, 1usize..5, 0..8)) {
            let mut d = DiffLayer::default();
            gaps.iter().for_each(|(l, n)| d.gap(*l, *n));
            for l in 0..40 {
                let r = d.row_of(l);
                prop_assert_eq!(d.gap_at(l), gaps.get(&l).copied().unwrap_or(0));
                for k in r - d.gap_at(l)..=r {
                    prop_assert_eq!(d.line_at(k), l);
                }
            }
        }
    }

    #[test]
    fn shifting_keeps_colors_on_their_lines() {
        let mut d = DiffLayer::default();
        d.mark(1..2, DiffKind::Changed);
        d.mark(5..7, DiffKind::Added);
        d.gap(9, 2);
        d.shift(3, 2);
        assert_eq!(d.kind_of(1), Some(DiffKind::Changed));
        assert_eq!(
            [6, 7, 8, 9].map(|l| d.kind_of(l).is_some()),
            [false, true, true, false]
        );
        assert_eq!(d.gap_at(11), 2);
        d.shift(3, -9);
        assert_eq!(d.row_of(3), 5);
    }
}
