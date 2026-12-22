//! İki görüntü arasındaki farkı tek düzenlemeye indirger ve konumları kaydırır.
use rp_text::{Edit, Snapshot};
use std::ops::Range;

/// Parçaları eşit uzunlukta dilimler halinde yan yana gezer. `f` `false` dönerse durur.
fn zip_chunks(
    a: &Snapshot,
    ra: Range<usize>,
    b: &Snapshot,
    rb: Range<usize>,
    mut f: impl FnMut(&[u8], &[u8]) -> bool,
) {
    let (mut ia, mut ib) = (a.chunks(ra), b.chunks(rb));
    let (mut ca, mut cb): (&[u8], &[u8]) = (&[], &[]);
    loop {
        if ca.is_empty() {
            let Some(c) = ia.next() else { return };
            ca = c;
        }
        if cb.is_empty() {
            let Some(c) = ib.next() else { return };
            cb = c;
        }
        let n = ca.len().min(cb.len());
        if !f(&ca[..n], &cb[..n]) {
            return;
        }
        (ca, cb) = (&ca[n..], &cb[n..]);
    }
}

/// Ortak belleği paylaşan parçalar karşılaştırılmaz; büyük dosyada da ucuzdur.
fn same(x: &[u8], y: &[u8]) -> bool {
    std::ptr::eq(x, y) || x == y
}

/// `before` → `after` farkını kapsayan tek düzenleme; içerik aynıysa `None`.
pub fn single_edit(before: &Snapshot, after: &Snapshot) -> Option<Edit> {
    let (n, m) = (before.len(), after.len());
    let mut prefix = 0;
    zip_chunks(before, 0..n, after, 0..m, |x, y| {
        if same(x, y) {
            prefix += x.len();
            return true;
        }
        prefix += x.iter().zip(y).take_while(|(p, q)| p == q).count();
        false
    });
    if prefix == n && prefix == m {
        return None;
    }
    // Sondan hizalı gez, son uyuşmazlığı bul.
    let common = n.min(m) - prefix;
    let (sa, sb) = (n - common, m - common);
    let (mut pos, mut last_mismatch) = (0, 0);
    zip_chunks(before, sa..n, after, sb..m, |x, y| {
        if !same(x, y)
            && let Some(i) = x.iter().zip(y).rposition(|(p, q)| p != q)
        {
            last_mismatch = pos + i + 1;
        }
        pos += x.len();
        true
    });
    Some(Edit {
        range: prefix..sa + last_mismatch,
        insert: after.read(prefix..sb + last_mismatch),
    })
}

/// Konumu düzenlemelerin sonrasına taşır; silinen bölgedeki konum eklenen metnin sonuna gider.
pub fn map_pos(pos: usize, edits: &[Edit]) -> usize {
    let mut delta = 0isize;
    for e in edits {
        if pos < e.range.start || (pos == e.range.start && !e.range.is_empty()) {
            break;
        }
        if pos < e.range.end {
            return (e.range.start as isize + delta) as usize + e.insert.len();
        }
        delta += e.insert.len() as isize - e.range.len() as isize;
    }
    (pos as isize + delta) as usize
}

/// Sıralı aralıkları kaydırır; düzenlemeye değenleri atar.
pub fn map_ranges(ranges: &mut Vec<Range<usize>>, edits: &[Edit]) {
    let (mut i, mut delta) = (0, 0isize);
    ranges.retain_mut(|r| {
        while i < edits.len() && edits[i].range.end <= r.start {
            delta += edits[i].insert.len() as isize - edits[i].range.len() as isize;
            i += 1;
        }
        if i < edits.len() && edits[i].range.start < r.end {
            return false;
        }
        *r = (r.start as isize + delta) as usize..(r.end as isize + delta) as usize;
        true
    });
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
    use rp_text::Buffer;

    fn check(a: &str, b: &str) {
        let (sa, sb) = (
            Buffer::from_bytes(a.into()).snapshot(),
            Buffer::from_bytes(b.into()).snapshot(),
        );
        match single_edit(&sa, &sb) {
            None => assert_eq!(a, b),
            Some(e) => {
                let mut buf = Buffer::from_bytes(a.into());
                buf.edit(std::slice::from_ref(&e), &[], &[], false).unwrap();
                assert_eq!(
                    buf.snapshot().read(0..usize::MAX),
                    b.as_bytes(),
                    "{a:?} {b:?} {e:?}"
                );
            }
        }
    }

    #[test]
    fn diff_reproduces_after() {
        let words = [
            "", "a", "aa", "aaa", "ab", "ba", "aba", "abab", "xay", "xaay", "axxa", "bbabb",
        ];
        for a in words {
            for b in words {
                check(a, b);
            }
        }
    }

    #[test]
    fn diff_is_minimal() {
        let a = Buffer::from_bytes(b"hello world".to_vec()).snapshot();
        let b = Buffer::from_bytes(b"hello big world".to_vec()).snapshot();
        let e = single_edit(&a, &b).unwrap();
        assert_eq!((e.range, e.insert.len()), (6..6, 4));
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
        assert_eq!([0, 2, 3, 4, 7, 8].map(|p| map_pos(p, &e)), [0, 2, 5, 5, 8, 10]);
        let mut r = vec![0..2, 1..3, 4..6, 7..9, 9..10];
        map_ranges(&mut r, &e);
        assert_eq!(r, [0..2, 5..7, 11..12]);
    }

    #[test]
    fn clamp_to_char() {
        let s = Buffer::from_bytes("aşb".into()).snapshot();
        assert_eq!([1, 2, 3, 99].map(|p| clamp_pos(&s, p)), [1, 1, 3, 4]);
    }
}
