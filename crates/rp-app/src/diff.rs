//! Konumları düzenlemelere göre kaydırır.
use rp_editor::EditSpan;
use rp_text::Snapshot;
use std::ops::Range;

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
    pub fn map(&self, p: usize) -> usize {
        if let Ok(i) = self.known.binary_search_by_key(&p, |k| k.0) {
            return self.known[i].1;
        }
        let Some((e, start)) = self.edit_before(p) else {
            return p;
        };
        if p >= e.range.end {
            return p - e.range.end + start + e.inserted;
        }
        let (old, new) = (self.before, self.after);
        let line = old.line_of(p);
        let first = new.line_of(*start);
        let last = new.line_of(start + e.inserted);
        let to = (first + line - old.line_of(e.range.start)).min(last);
        let col = p - old.line_start(line).unwrap_or(p);
        let r = new.line_range(to).unwrap_or(*start..*start);
        clamp_pos(new, (r.start + col).min(r.end))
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
        assert_eq!([0, 1, 3, 6, 7, 8, 10].map(|p| m.map(p)), [0, 1, 4, 6, 7, 8, 11]);
        assert_eq!(m.map(5), 99);
        assert!(m.is_inside(3) && !m.is_inside(1) && !m.is_inside(9));
    }

    #[test]
    fn clamp_to_char() {
        let s = Buffer::from_bytes("aşb".into()).snapshot();
        assert_eq!([1, 2, 3, 99].map(|p| clamp_pos(&s, p)), [1, 1, 3, 4]);
    }
}
