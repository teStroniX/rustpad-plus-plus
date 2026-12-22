//! Düzenleme sonrası konum kaydırma.
use rp_text::Edit;
use std::ops::Range;

/// Eklenen metni taşımayan düzenleme; konum kaydırmak için yeterlidir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditSpan {
    /// Düzenleme öncesi koordinatlarda değişen aralık.
    pub range: Range<usize>,
    /// Eklenen bayt sayısı.
    pub inserted: usize,
    /// Eklenen metin `\n` ile mi bitiyor? Yer imlerinin satırla kayması buna bağlıdır.
    pub ends_line: bool,
}

impl From<&Edit> for EditSpan {
    fn from(e: &Edit) -> Self {
        Self {
            range: e.range.clone(),
            inserted: e.inserted(),
            ends_line: e.ends_line(),
        }
    }
}

/// Kaydırma için gereken bilgi.
pub trait Change {
    fn range(&self) -> &Range<usize>;
    fn inserted(&self) -> usize;
    fn ends_line(&self) -> bool;
}

impl Change for Edit {
    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn inserted(&self) -> usize {
        self.insert.len()
    }
    fn ends_line(&self) -> bool {
        self.insert.last() == Some(&b'\n')
    }
}

impl Change for EditSpan {
    fn range(&self) -> &Range<usize> {
        &self.range
    }
    fn inserted(&self) -> usize {
        self.inserted
    }
    fn ends_line(&self) -> bool {
        self.ends_line
    }
}

/// Eski koordinatları yeniye çevirir. Kurulumu O(düzenleme), sorgusu O(log).
pub struct Mapper<'a, E> {
    edits: &'a [E],
    /// `cum[i]`: ilk `i` düzenlemenin toplam uzunluk farkı.
    cum: Vec<isize>,
}

impl<'a, E: Change> Mapper<'a, E> {
    pub fn new(edits: &'a [E]) -> Self {
        let mut cum = Vec::with_capacity(edits.len() + 1);
        let mut d = 0;
        cum.push(0);
        for e in edits {
            d += e.inserted() as isize - e.range().len() as isize;
            cum.push(d);
        }
        Self { edits, cum }
    }

    /// `right`: tam bu konuma yapılan eklemenin sağında kal.
    pub fn map(&self, p: usize, right: bool) -> usize {
        self.from(self.edits.partition_point(|e| e.range().end < p), p, right)
    }

    fn from(&self, mut i: usize, p: usize, right: bool) -> usize {
        while let Some(e) = self.edits.get(i).filter(|e| e.range().start <= p) {
            let at = |x: usize| (x as isize + self.cum[i]) as usize;
            if e.range().is_empty() {
                if !right {
                    return at(p);
                }
            } else if e.range().start == p {
                return at(p);
            } else if p < e.range().end {
                return at(e.range().start) + if right { e.inserted() } else { 0 };
            }
            i += 1;
        }
        (p as isize + self.cum[i]) as usize
    }

    /// Azalmayan sırayla sorulan konumlar için; toplam maliyet O(konum + düzenleme).
    pub fn cursor(&self) -> impl FnMut(usize, bool) -> usize + '_ {
        let mut i = 0;
        move |p, right| {
            while self.edits.get(i).is_some_and(|e| e.range().end < p) {
                i += 1;
            }
            self.from(i, p, right)
        }
    }

    pub fn first(&self) -> usize {
        self.edits.first().map_or(usize::MAX, |e| e.range().start)
    }

    /// `r`'ye değen ilk düzenlemenin başlangıcı.
    pub fn touching(&self, r: &Range<usize>) -> Option<usize> {
        let i = self.edits.partition_point(|e| e.range().end < r.start);
        self.edits.get(i).map(|e| e.range().start).filter(|s| *s <= r.end)
    }

    /// Yer imleri satırla birlikte kalır: satır başına yazmak itmez, satır eklemek iter.
    pub fn bookmarks(&self, marks: &mut [usize]) {
        let from = marks.partition_point(|p| *p < self.first());
        let mut map = self.cursor();
        for p in &mut marks[from..] {
            let i = self.edits.partition_point(|e| e.range().start < *p);
            let pushed = self.edits[i..]
                .iter()
                .take_while(|e| e.range().start == *p)
                .any(|e| e.range().is_empty() && e.ends_line());
            *p = map(*p, pushed);
        }
    }

    /// Eşleşmeleri kaydırır, silinenleri atar; etkin eşleşmenin yeni sırasını döner.
    pub fn matches(&self, list: &mut Vec<Range<usize>>, active: Option<usize>) -> Option<usize> {
        let first = self.first();
        let from = list.partition_point(|m| m.end < first);
        let mut map = self.cursor();
        let (mut w, mut act) = (from, active.filter(|a| *a < from));
        for i in from..list.len() {
            let m = list[i].clone();
            let start = map(m.start, !m.is_empty());
            let end = if m.is_empty() {
                start
            } else {
                map(m.end, false).max(start)
            };
            if start == end && !m.is_empty() {
                continue;
            }
            if active == Some(i) {
                act = Some(w);
            }
            list[w] = start..end;
            w += 1;
        }
        list.truncate(w);
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(r: Range<usize>, t: &str) -> Edit {
        Edit {
            range: r,
            insert: t.into(),
        }
    }

    #[test]
    fn table() {
        let edits = [e(2..2, "xx"), e(5..8, "y"), e(8..8, "zz"), e(10..12, "")];
        let m = Mapper::new(&edits);
        // (konum, sol, sağ)
        for (p, l, r) in [
            (0, 0, 0),
            (2, 2, 4),
            (3, 5, 5),
            (5, 7, 7),
            (6, 7, 8),
            (8, 8, 10),
            (9, 11, 11),
            (10, 12, 12),
            (11, 12, 12),
            (12, 12, 12),
            (20, 20, 20),
        ] {
            assert_eq!((m.map(p, false), m.map(p, true)), (l, r), "{p}");
        }
    }

    #[test]
    fn million_edits_and_marks() {
        let edits: Vec<_> = (0..1_000_000).map(|i| e(i * 10..i * 10 + 1, "abc")).collect();
        let m = Mapper::new(&edits);
        let mut marks: Vec<usize> = (0..1_000_000).map(|i| i * 10 + 5).collect();
        let mut ms: Vec<_> = marks.iter().map(|p| *p..*p + 2).collect();
        let t = std::time::Instant::now();
        m.bookmarks(&mut marks);
        assert_eq!(m.matches(&mut ms, Some(999_999)), Some(999_999));
        assert!(t.elapsed().as_secs() < 2, "{:?}", t.elapsed());
        assert_eq!(marks[999_999], 9_999_995 + 2_000_000);
        assert_eq!(ms[1], 19..21);
    }

    #[test]
    fn deleted_matches_go_away() {
        let edits = [e(3..9, "")];
        let mut ms = vec![0..2, 4..6, 10..12];
        let act = Mapper::new(&edits).matches(&mut ms, Some(2));
        assert_eq!((ms, act), (vec![0..2, 4..6], Some(1)));
    }

    #[test]
    fn bookmark_sticks_to_its_line() {
        let mut b = vec![4];
        Mapper::new(&[e(4..4, "x")]).bookmarks(&mut b);
        assert_eq!(b, [4]);
        Mapper::new(&[e(4..4, "\r\n")]).bookmarks(&mut b);
        assert_eq!(b, [6]);
    }
}
