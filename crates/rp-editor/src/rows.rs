//! Gizli satırlar: katlanan bloklar ya da süzülen belge. Ekrandaki satır sırası ile belge satırını
//! birbirine çevirir.
use crate::DiffLayer;
use std::ops::Range;
use std::sync::Arc;

/// Gizlenen satır aralıkları: sıralı, ayrık ve bitişik olmayan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hidden {
    /// Aralık ve ondan önce gizlenen satır sayısı.
    ranges: Vec<(Range<usize>, usize)>,
}

impl Hidden {
    /// Aralıklar başlarına göre sıralı eklenir; iç içe ve bitişik olanlar birleşir.
    pub fn push(&mut self, lines: Range<usize>) {
        if lines.is_empty() {
            return;
        }
        match self.ranges.last_mut() {
            Some((last, _)) if lines.start <= last.end => last.end = last.end.max(lines.end),
            Some((last, before)) => {
                let before = *before + last.len();
                self.ranges.push((lines, before));
            }
            None => self.ranges.push((lines, 0)),
        }
    }

    /// Yalnızca `lines` (sıralı) görünür. Sonradan eklenen satırlar da gizlidir.
    pub fn except(lines: impl IntoIterator<Item = usize>) -> Self {
        let mut out = Self::default();
        let mut from = 0;
        for l in lines {
            out.push(from..l);
            from = l + 1;
        }
        out.push(from..usize::MAX);
        out
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// `line` gizliyse onu saklayan aralık.
    pub(crate) fn around(&self, line: usize) -> Option<&Range<usize>> {
        let i = self.ranges.partition_point(|(r, _)| r.end <= line);
        self.ranges.get(i).map(|(r, _)| r).filter(|r| r.start <= line)
    }

    /// `line`'dan önceki görünür satır sayısı.
    fn before(&self, line: usize) -> usize {
        let i = self.ranges.partition_point(|(r, _)| r.start < line);
        i.checked_sub(1).map_or(line, |i| {
            let (r, before) = &self.ranges[i];
            line - before - (line.min(r.end) - r.start)
        })
    }

    /// Satırın sırası; gizli satır üstündeki görünür satırla aynı yerdedir.
    pub(crate) fn row_of(&self, line: usize) -> usize {
        let hidden = self.around(line).is_some();
        self.before(line).saturating_sub(hidden as usize)
    }

    /// Sıradaki belge satırı.
    pub(crate) fn line_at(&self, row: usize) -> usize {
        // Aralığın önünde `r.start - before` görünür satır vardır.
        let i = self.ranges.partition_point(|(r, before)| r.start - before <= row);
        i.checked_sub(1).map_or(row, |i| {
            let (r, before) = &self.ranges[i];
            row.saturating_add(before + r.len())
        })
    }

    pub(crate) fn rows(&self, lines: usize) -> usize {
        self.before(lines)
    }

    /// Satırın kendisi ya da en yakın görünür satır; önce üstüne bakılır.
    pub(crate) fn shown(&self, line: usize, lines: usize) -> usize {
        match self.around(line) {
            None => line,
            Some(r) if r.start > 0 => r.start - 1,
            Some(r) if r.end < lines => r.end,
            Some(_) => line,
        }
    }
}

/// Belge satırı ile çubuktaki satır arasındaki eşleme: hizalama boşlukları ya da gizli satırlar.
#[derive(Clone, Default)]
pub struct RowMap {
    pub diff: Option<Arc<DiffLayer>>,
    pub hidden: Option<Arc<Hidden>>,
}

impl RowMap {
    pub fn row_of(&self, line: usize) -> usize {
        match (&self.diff, &self.hidden) {
            (Some(d), _) => d.row_of(line),
            (_, Some(h)) => h.row_of(line),
            _ => line,
        }
    }
    pub fn line_at(&self, row: usize) -> usize {
        match (&self.diff, &self.hidden) {
            (Some(d), _) => d.line_at(row),
            (_, Some(h)) => h.line_at(row),
            _ => row,
        }
    }
    pub fn rows(&self, lines: usize) -> usize {
        match (&self.diff, &self.hidden) {
            (Some(d), _) => d.rows(lines),
            (_, Some(h)) => h.rows(lines).max(1),
            _ => lines,
        }
    }
    /// Katmanın değiştiğini anlamaya yarar.
    pub fn id(&self) -> (usize, usize) {
        (
            self.diff.as_ref().map_or(0, |d| Arc::as_ptr(d) as usize),
            self.hidden.as_ref().map_or(0, |h| Arc::as_ptr(h) as usize),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn nested_and_adjacent_ranges_merge() {
        let mut h = Hidden::default();
        for r in [2..6, 3..4, 6..7, 9..10] {
            h.push(r);
        }
        assert_eq!(h.ranges, [(2..7, 0), (9..10, 5)]);
        assert_eq!(h.rows(12), 6);
        assert_eq!([0, 1, 7, 8, 10, 11].map(|l| h.row_of(l)), [0, 1, 2, 3, 4, 5]);
        assert_eq!([3, 9].map(|l| h.row_of(l)), [1, 3]);
        assert_eq!([3, 9, 0].map(|l| h.shown(l, 12)), [1, 8, 0]);
    }

    #[test]
    fn only_listed_lines_show() {
        let h = Hidden::except([1, 2, 5]);
        assert_eq!(h.rows(100), 3);
        assert_eq!([0, 1, 2].map(|r| h.line_at(r)), [1, 2, 5]);
        assert_eq!([0, 50].map(|l| h.shown(l, 100)), [1, 5]);
        assert_eq!(Hidden::except([]).rows(9), 0);
    }

    proptest! {
        #[test]
        fn mapping_matches_a_plain_list(hidden in proptest::collection::btree_set(0usize..40, 0..30)) {
            let mut h = Hidden::default();
            hidden.iter().for_each(|l| h.push(*l..*l + 1));
            let shown: Vec<_> = (0..40).filter(|l| !hidden.contains(l)).collect();
            prop_assert_eq!(h.rows(40), shown.len());
            for (row, line) in shown.iter().enumerate() {
                prop_assert_eq!(h.row_of(*line), row);
                prop_assert_eq!(h.line_at(row), *line);
                prop_assert!(h.around(*line).is_none());
            }
            for l in hidden {
                let above = shown.iter().filter(|s| **s < l).count();
                prop_assert_eq!(h.row_of(l), above.saturating_sub(1));
                prop_assert!(h.around(l).is_some_and(|r| r.contains(&l)));
            }
        }
    }
}
