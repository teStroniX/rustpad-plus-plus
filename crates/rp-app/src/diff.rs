//! Konumları düzenlemelere göre kaydırır.
use rp_editor::EditSpan;
use rp_text::Snapshot;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// Konumu düzenlemelerin sonrasına taşır; silinen bölgedeki konum eklenen metnin sonuna gider.
pub fn map_pos(pos: usize, edits: &[EditSpan]) -> usize {
    let mut delta = 0isize;
    for e in edits {
        if pos < e.range.start || (pos == e.range.start && !e.range.is_empty()) {
            break;
        }
        if pos < e.range.end {
            return (e.range.start as isize + delta) as usize + e.inserted;
        }
        delta += e.inserted as isize - e.range.len() as isize;
    }
    (pos as isize + delta) as usize
}

/// Sıralı aralıkları kaydırır; düzenlemeye değenleri atar.
pub fn map_ranges(ranges: &mut Vec<Range<usize>>, edits: &[EditSpan]) {
    let (mut i, mut delta) = (0, 0isize);
    ranges.retain_mut(|r| {
        while i < edits.len() && edits[i].range.end <= r.start {
            delta += edits[i].inserted as isize - edits[i].range.len() as isize;
            i += 1;
        }
        if i < edits.len() && edits[i].range.start < r.end {
            return false;
        }
        *r = (r.start as isize + delta) as usize..(r.end as isize + delta) as usize;
        true
    });
}

/// Bir adımın konumları taşıması. Binlerce değişiklik tek düzenlemede toplanınca blok, el değmemiş
/// metni de değiştirir; içindeki konum bloğun ucuna değil, kendi satırına gider.
pub struct Remap<'a> {
    /// (düzenleme, sonrasındaki başlangıcı)
    edits: Vec<(&'a EditSpan, usize)>,
    before: &'a Snapshot,
    after: &'a Snapshot,
    /// Kesin bilinen (eski, yeni) çiftler, eskiye göre sıralı.
    known: &'a [(usize, usize)],
    /// İçine konum düşen blokların satır eşlemesi.
    blocks: RefCell<HashMap<usize, Rc<Block>>>,
}

impl<'a> Remap<'a> {
    pub fn new(
        edits: &'a [EditSpan],
        before: &'a Snapshot,
        after: &'a Snapshot,
        known: &'a [(usize, usize)],
    ) -> Self {
        let mut delta = 0isize;
        let edits = edits
            .iter()
            .map(|e| {
                let start = (e.range.start as isize + delta) as usize;
                delta += e.inserted as isize - e.range.len() as isize;
                (e, start)
            })
            .collect();
        Self {
            edits,
            before,
            after,
            known,
            blocks: RefCell::default(),
        }
    }
    fn edit_before(&self, p: usize) -> Option<&(&'a EditSpan, usize)> {
        let i = self.edits.partition_point(|(e, _)| e.range.start < p);
        self.edits.get(i.checked_sub(1)?)
    }
    /// Konum değişen bir aralığın içinde mi?
    pub fn is_inside(&self, p: usize) -> bool {
        self.edit_before(p).is_some_and(|(e, _)| p < e.range.end)
    }
    /// Konumların içine düştüğü blokların eski ve yeni boyutları toplamı; `map` bunları eşler.
    pub fn cost(&self, positions: &[usize]) -> usize {
        let mut last = usize::MAX;
        let mut at: Vec<_> = positions
            .iter()
            .filter(|p| self.is_inside(**p) && self.known.binary_search_by_key(*p, |k| k.0).is_err())
            .map(|&p| self.edits.partition_point(|(e, _)| e.range.start < p) - 1)
            .collect();
        at.sort_unstable();
        at.into_iter()
            .filter(|i| std::mem::replace(&mut last, *i) != *i)
            .map(|i| self.edits[i].0.range.len() + self.edits[i].0.inserted)
            .sum()
    }
    /// `after`: tam konuma eklenen metnin ardına geçilir (yer imi), yoksa önünde kalınır (imleç).
    pub fn map(&self, p: usize, after: bool) -> usize {
        if let Ok(i) = self.known.binary_search_by_key(&p, |k| k.0) {
            return self.known[i].1;
        }
        let i = self.edits.partition_point(|(e, _)| e.range.start < p);
        if after
            && let Some((e, start)) = self.edits.get(i)
            && e.range == (p..p)
        {
            return start + e.inserted;
        }
        let Some((e, start)) = self.edit_before(p) else {
            return p;
        };
        if p >= e.range.end {
            return p - e.range.end + start + e.inserted;
        }
        let (old, new) = (self.before, self.after);
        let block = self.blocks.borrow().get(&i).cloned();
        let block = block.unwrap_or_else(|| {
            let b = Rc::new(Block::new(
                old.read(e.range.clone()),
                new.read(*start..start + e.inserted),
            ));
            self.blocks.borrow_mut().insert(i, b.clone());
            b
        });
        if let Some(to) = block.map(p - e.range.start, after) {
            return clamp_pos(new, start + to);
        }
        let line = old.line_of(p);
        let first = new.line_of(*start);
        let last = new.line_of(start + e.inserted);
        let to = (first + line - old.line_of(e.range.start)).min(last);
        let col = p - old.line_start(line).unwrap_or(p);
        let r = new.line_range(to).unwrap_or(*start..*start);
        clamp_pos(new, (r.start + col).min(r.end))
    }
}

/// Bir bloğun eski ve yeni metni arasındaki ilişki; işlem bilinmediğinden metinden anlaşılır.
enum Relation {
    /// Satır numaraları korunur.
    Numbered,
    /// Eski satırların yenileri. `None`: satır silindi.
    Moved(Vec<Option<usize>>),
    /// Satırlar eklendi; eski satırların yenileri.
    Added(Vec<usize>),
    /// Yalnızca boşluklar ve satır sonları değişti.
    Spacing,
}

struct Block {
    old: Vec<u8>,
    new: Vec<u8>,
    old_lines: Vec<usize>,
    new_lines: Vec<usize>,
    relation: Relation,
}

/// Satır başlangıçları; sonda metnin bir fazlası.
fn line_starts(s: &[u8]) -> Vec<usize> {
    let ends = s
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i + 1);
    std::iter::once(0).chain(ends).chain([s.len() + 1]).collect()
}

/// Satırın içeriği, satır sonu olmadan.
fn content<'a>(s: &'a [u8], starts: &[usize], i: usize) -> &'a [u8] {
    let line = &s[starts[i]..starts[i + 1] - 1];
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// `few` satırları `many` içinde aynı sırayla geçiyorsa her birinin yeri.
fn subsequence(few: &[&[u8]], many: &[&[u8]]) -> Option<Vec<usize>> {
    let mut at = 0;
    few.iter()
        .map(|l| {
            at += many[at..].iter().position(|m| m == l)? + 1;
            Some(at - 1)
        })
        .collect()
}

/// Aynı satırların yeni sırası. Eş satırlar kendi aralarında sıralarını korur.
fn permutation(old: &[&[u8]], new: &[&[u8]]) -> Option<Vec<usize>> {
    if old.len() != new.len() {
        return None;
    }
    // Sondaki satır sonunun ardındaki boş parça yerinde kalır.
    let n = old.len() - usize::from(old.last() == new.last());
    if (0..n).all(|i| old[i] == new[n - 1 - i]) {
        return Some(
            (0..old.len())
                .map(|i| if i < n { n - 1 - i } else { i })
                .collect(),
        );
    }
    // İçerik -> sıradaki eşi; eşler `next` ile zincirlenir.
    let mut heads: HashMap<&[u8], usize> = HashMap::with_capacity(new.len());
    let mut next = vec![usize::MAX; new.len()];
    for (i, l) in new.iter().enumerate().rev() {
        if let Some(h) = heads.insert(l, i) {
            next[i] = h;
        }
    }
    old.iter()
        .map(|l| {
            let h = heads.get_mut(l).filter(|h| **h != usize::MAX)?;
            Some(std::mem::replace(h, next[*h]))
        })
        .collect()
}

fn is_blank(b: &u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

impl Block {
    fn new(old: Vec<u8>, new: Vec<u8>) -> Self {
        let (old_lines, new_lines) = (line_starts(&old), line_starts(&new));
        let relation = {
            let split =
                |s, l: &[usize]| -> Vec<&[u8]> { (0..l.len() - 1).map(|i| content(s, l, i)).collect() };
            let (a, b) = (split(&old, &old_lines), split(&new, &new_lines));
            let removed = || {
                let kept = subsequence(&b, &a).filter(|_| a.len() > b.len())?;
                let mut to = vec![None; a.len()];
                for (i, k) in kept.into_iter().enumerate() {
                    to[k] = Some(i);
                }
                Some(Relation::Moved(to))
            };
            let added = || {
                (a.len() < b.len())
                    .then(|| subsequence(&a, &b))?
                    .map(Relation::Added)
            };
            let moved = || {
                (a != b)
                    .then(|| permutation(&a, &b))?
                    .map(|p| Relation::Moved(p.into_iter().map(Some).collect()))
            };
            let spacing = || {
                let ink = |s| <[u8]>::iter(s).filter(|b| !is_blank(b));
                (a.len() != b.len() && ink(&old).eq(ink(&new))).then_some(Relation::Spacing)
            };
            removed()
                .or_else(added)
                .or_else(moved)
                .or_else(spacing)
                .unwrap_or(Relation::Numbered)
        };
        Self {
            old,
            new,
            old_lines,
            new_lines,
            relation,
        }
    }

    /// Blok içindeki konumun yeni yeri; satır numarası yeterliyse `None`.
    fn map(&self, p: usize, after: bool) -> Option<usize> {
        let line = self.old_lines.partition_point(|s| *s <= p) - 1;
        let col = p - self.old_lines[line];
        let at = |i: usize| (self.new_lines[i] + col).min(self.new_lines[i + 1] - 1);
        Some(match &self.relation {
            Relation::Numbered => return None,
            Relation::Moved(to) => match to[line] {
                Some(i) => at(i),
                // Silinen satırın yerini sıradaki kalan satır alır.
                None => {
                    let next = to[line..].iter().find_map(|t| *t);
                    next.map_or(self.new.len(), |i| self.new_lines[i])
                }
            },
            // Satır başındaki imleç, önüne eklenen satırların önünde kalır.
            Relation::Added(to) if col == 0 && !after => {
                self.new_lines[line.checked_sub(1).map_or(0, |i| to[i] + 1)]
            }
            Relation::Added(to) => at(to[line]),
            Relation::Spacing => self.map_spacing(p),
        })
    }

    /// Konum, boşluk olmayan aynı karakterlerin arasında kalır.
    fn map_spacing(&self, p: usize) -> usize {
        let count = self.old[..p].iter().filter(|b| !is_blank(b)).count();
        // `count` karakterin bittiği ve sıradakinin başladığı yer.
        let gap = |s: &[u8]| {
            let mut ink = (0..s.len()).filter(|&i| !is_blank(&s[i]));
            let end = count
                .checked_sub(1)
                .map_or(0, |n| ink.nth(n).map_or(0, |i| i + 1));
            (end, ink.next().unwrap_or(s.len()))
        };
        let (old, new) = (gap(&self.old), gap(&self.new));
        if p == old.0 {
            new.0
        } else if old.1 - old.0 == new.1 - new.0 {
            new.0 + p - old.0
        } else {
            new.1
        }
    }
}

/// Konumu belgeye ve UTF-8 karakter sınırına kırpar.
pub fn clamp_pos(s: &Snapshot, pos: usize) -> usize {
    let mut p = pos.min(s.len());
    for _ in 0..3 {
        if p > 0 && s.byte_at(p).is_some_and(|b| b & 0xC0 == 0x80) {
            p -= 1;
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::{Buffer, Edit};

    fn spans(e: &[Edit]) -> Vec<EditSpan> {
        e.iter().map(EditSpan::from).collect()
    }

    #[test]
    fn positions_and_ranges_shift() {
        let e = [
            Edit {
                range: 2..4,
                insert: b"xyz".to_vec(),
            },
            Edit {
                range: 8..8,
                insert: b"!".to_vec(),
            },
        ];
        let e = spans(&e);
        assert_eq!([0, 2, 3, 4, 7, 8].map(|p| map_pos(p, &e)), [0, 2, 5, 5, 8, 10]);
        let mut r = vec![0..2, 1..3, 4..6, 7..9, 9..10];
        map_ranges(&mut r, &e);
        assert_eq!(r, [0..2, 5..7, 11..12]);
    }

    #[test]
    fn positions_inside_a_block_keep_their_line() {
        let mut b = Buffer::from_bytes("a1\nşb\ncd\nson".into());
        let before = b.snapshot();
        let e = [Edit {
            range: 1..9,
            insert: "22\nş\nxcd".into(),
        }];
        b.edit(&e, &[], &[], false).unwrap();
        let (after, e) = (b.snapshot(), spans(&e));
        let m = Remap::new(&e, &before, &after, &[(5, 99)]);
        // Satır başları satır başında, uzun sütun satır sonunda kalır.
        assert_eq!(
            [0, 1, 3, 6, 7, 8, 10].map(|p| m.map(p, true)),
            [0, 1, 4, 6, 7, 8, 11]
        );
        assert_eq!(m.map(5, true), 99);
        assert!(m.is_inside(3) && !m.is_inside(1) && !m.is_inside(9));
    }

    #[test]
    fn blocks_follow_lines_and_spacing() {
        let map = |old: &str, new: &str, p: usize| Block::new(old.into(), new.into()).map(p, false);
        // Birleştirme: satır içindeki boşluklar da yerinde kalır; geri alma.
        let (rows, one) = ("a  b\n  c\nd", "a  b c d");
        assert_eq!(
            [0, 1, 2, 4, 5, 7, 8, 9].map(|p| map(rows, one, p).unwrap()),
            [0, 1, 2, 4, 5, 5, 6, 7]
        );
        assert_eq!([2, 4, 5, 7].map(|p| map(one, rows, p).unwrap()), [2, 4, 7, 9]);
        // Eş satırlar sıralamada kendi sıralarını korur.
        assert_eq!(
            [0, 2, 4, 6].map(|p| map("b\na\nb\na", "a\na\nb\nb", p).unwrap()),
            [4, 0, 6, 2]
        );
        // Aynı sayıda satırda içerik değişmişse satır numarası geçerlidir.
        assert_eq!(map("a\nb", "  a\n  b", 2), None);
        // Sondaki satırlar silindi.
        assert_eq!(map("\nx\ny", "", 3), Some(0));
    }

    #[test]
    fn clamp_to_char() {
        let s = Buffer::from_bytes("aşb".into()).snapshot();
        assert_eq!([1, 2, 3, 99].map(|p| clamp_pos(&s, p)), [1, 1, 3, 4]);
    }
}
