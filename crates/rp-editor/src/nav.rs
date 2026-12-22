//! Belge üzerinde sınır, satır ve sözcük hareketleri. Hepsi sınırlı pencere okur.
use crate::unit::{Kind, MAX_UNIT, Unit, decode, unit_at, units};
use rp_text::Snapshot;
use std::ops::{ControlFlow, Range};

const WINDOW: usize = 8192;
/// Sözcük aramasının tek yönde tarayacağı en fazla bayt.
const WORD_LIMIT: usize = 1 << 20;

/// Gösterilebilir satır sayısı. İndeks sürerken son satırın sonu bilinmediği için sayılmaz.
pub fn known_lines(s: &Snapshot) -> usize {
    let n = s.line_count().max(1);
    if s.index_ready() { n } else { (n - 1).max(1) }
}

/// Satır içeriği (satır sonu hariç).
pub fn line_range(s: &Snapshot, line: usize) -> Range<usize> {
    if s.index_ready() || line + 1 < s.line_count() {
        return s.line_range(line).unwrap_or(s.len()..s.len());
    }
    // Sonraki satır başı bilinmiyor: yakındaki satır sonunu kendimiz ararız.
    let start = s.line_start(line).unwrap_or(s.len());
    let mut at = start;
    for c in s.chunks(start..start.saturating_add(1 << 16)) {
        if let Some(i) = memchr::memchr(b'\n', c) {
            let end = at + i;
            let cr = end > start && s.byte_at(end - 1) == Some(b'\r');
            return start..end - cr as usize;
        }
        at += c.len();
    }
    start..at
}

/// `pos`'u içeren satır ve aralığı.
pub fn line_at(s: &Snapshot, pos: usize) -> (usize, Range<usize>) {
    let line = s.line_of(pos.min(s.len())).min(known_lines(s) - 1);
    (line, line_range(s, line))
}

/// `range` içindeki parçaları sırayla verir; `range.start` sınırda olmalı. Durulan konumu döner.
pub fn scan(
    s: &Snapshot,
    range: Range<usize>,
    mut f: impl FnMut(usize, Unit, &[u8]) -> ControlFlow<()>,
) -> usize {
    let mut pos = range.start;
    while pos < range.end {
        let to = range.end.min(pos + WINDOW);
        let buf = s.read(pos..to);
        if buf.is_empty() {
            break;
        }
        let mut i = 0;
        while i < buf.len() && (to == range.end || buf.len() - i >= MAX_UNIT) {
            let u = unit_at(&buf[i..]);
            if f(pos + i, u, &buf[i..i + u.len]).is_break() {
                return pos + i;
            }
            i += u.len;
        }
        pos += i;
    }
    pos
}

/// `pos`'u satır içindeki parça sınırına aşağı yuvarlar.
pub fn floor(s: &Snapshot, r: &Range<usize>, pos: usize) -> usize {
    if pos <= r.start || pos >= r.end {
        return pos.clamp(r.start, r.end);
    }
    if s.byte_at(pos).is_some_and(|b| b < 0x80) {
        return pos;
    }
    let w = pos.saturating_sub(MAX_UNIT).max(r.start);
    let buf = s.read(w..(pos + MAX_UNIT).min(r.end));
    let rel = pos - w;
    let mut i = match buf[..rel].iter().rposition(|b| *b < 0x80) {
        Some(i) => i,
        None if w == r.start => 0,
        None => buf[..rel]
            .iter()
            .take(3)
            .take_while(|b| **b & 0xc0 == 0x80)
            .count(),
    };
    while i < rel {
        let n = unit_at(&buf[i..]).len;
        if i + n > rel {
            break;
        }
        i += n;
    }
    w + i
}

fn unit_end(s: &Snapshot, r: &Range<usize>, pos: usize) -> usize {
    pos + unit_at(&s.read(pos..(pos + MAX_UNIT).min(r.end))).len
}

pub fn next(s: &Snapshot, pos: usize) -> usize {
    let (_, r) = line_at(s, pos);
    if pos < r.end {
        return unit_end(s, &r, pos);
    }
    match (s.byte_at(pos), s.byte_at(pos + 1)) {
        (Some(b'\n'), _) => pos + 1,
        (Some(b'\r'), Some(b'\n')) => pos + 2,
        _ => pos,
    }
}

pub fn prev(s: &Snapshot, pos: usize) -> usize {
    let (line, r) = line_at(s, pos);
    if pos > r.start {
        return floor(s, &r, pos - 1);
    }
    if line == 0 { 0 } else { line_range(s, line - 1).end }
}

/// Geçerli imleç konumuna aşağı yuvarlar.
pub fn snap(s: &Snapshot, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let (_, r) = line_at(s, pos);
    // Henüz indekslenmeyen bölgede satır bilinmez; konuma dokunma.
    if !s.index_ready() && pos > r.end + 2 {
        return pos;
    }
    floor(s, &r, pos)
}

/// Geçerli imleç konumuna yukarı yuvarlar.
pub fn snap_up(s: &Snapshot, pos: usize) -> usize {
    let p = snap(s, pos);
    if p < pos.min(s.len()) { next(s, p) } else { p }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Space,
    Word,
    Punct,
    Other,
}

pub fn class(u: Unit, b: &[u8]) -> Class {
    match u.kind {
        Kind::Space | Kind::Tab => Class::Space,
        Kind::Raw(_) | Kind::Control(_) => Class::Other,
        Kind::Text => match decode(b) {
            Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
            Some(c) if c.is_whitespace() => Class::Space,
            _ => Class::Punct,
        },
    }
}

/// `pos`'tan sola doğru parçaları gezer.
fn scan_back(s: &Snapshot, r: &Range<usize>, pos: usize, mut f: impl FnMut(usize, Class) -> ControlFlow<()>) {
    let mut end = pos;
    while end > r.start && pos - end < WORD_LIMIT {
        let w = floor(s, r, end.saturating_sub(1024).max(r.start));
        let buf = s.read(w..end);
        let list: Vec<_> = units(&buf)
            .map(|(i, u)| (w + i, class(u, &buf[i..i + u.len])))
            .collect();
        for &(p, c) in list.iter().rev() {
            if f(p, c).is_break() {
                return;
            }
        }
        end = w;
    }
}

pub fn word_right(s: &Snapshot, pos: usize) -> usize {
    let (_, r) = line_at(s, pos);
    if pos >= r.end {
        return next(s, pos);
    }
    let mut run = None;
    let end = r.end.min(pos.saturating_add(WORD_LIMIT));
    scan(s, pos..floor(s, &r, end), |_, u, b| {
        let c = class(u, b);
        match run {
            None => run = Some(c),
            Some(k) if k == c => {}
            Some(_) if c == Class::Space => run = Some(c),
            Some(_) => return ControlFlow::Break(()),
        }
        ControlFlow::Continue(())
    })
}

pub fn word_left(s: &Snapshot, pos: usize) -> usize {
    let (_, r) = line_at(s, pos);
    if pos <= r.start {
        return prev(s, pos);
    }
    let (mut run, mut at) = (Class::Space, pos);
    scan_back(s, &r, pos, |p, c| {
        if run == Class::Space && c != Class::Space {
            run = c;
        }
        if c != run {
            return ControlFlow::Break(());
        }
        at = p;
        ControlFlow::Continue(())
    });
    at
}

/// `pos`'un sağındaki (satır sonunda solundaki) aynı sınıftan parça dizisi.
pub fn word_at(s: &Snapshot, pos: usize) -> Range<usize> {
    let (_, r) = line_at(s, pos);
    if r.is_empty() {
        return pos..pos;
    }
    let at = if pos >= r.end {
        floor(s, &r, r.end - 1)
    } else {
        pos.max(r.start)
    };
    let mut k = None;
    let limit = floor(s, &r, r.end.min(at.saturating_add(WORD_LIMIT)));
    let end = scan(s, at..limit, |_, u, b| {
        let c = class(u, b);
        if *k.get_or_insert(c) == c {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    let mut start = at;
    scan_back(s, &r, at, |p, c| {
        if Some(c) != k {
            return ControlFlow::Break(());
        }
        start = p;
        ControlFlow::Continue(())
    });
    start..end
}

/// İmlecin değdiği sözcük; yoksa boş aralık.
pub fn word_touching(s: &Snapshot, pos: usize) -> Range<usize> {
    let (_, r) = line_at(s, pos);
    let is_word = |w: &Range<usize>| {
        decode(&s.read(w.start..w.start + 4)).is_some_and(|c| c.is_alphanumeric() || c == '_')
    };
    let right = word_at(s, pos);
    if is_word(&right) {
        return right;
    }
    if pos > r.start {
        let left = word_at(s, prev(s, pos));
        if is_word(&left) {
            return left;
        }
    }
    pos..pos
}

/// Satır başındaki boşlukların bittiği yer.
pub fn first_non_blank(s: &Snapshot, r: &Range<usize>) -> usize {
    let mut at = r.start;
    for c in s.chunks(r.start..r.end.min(r.start + (1 << 16))) {
        match c.iter().position(|b| !matches!(b, b' ' | b'\t')) {
            Some(i) => return at + i,
            None => at += c.len(),
        }
    }
    at
}

/// `from` sütunundan başlayıp `range` sonundaki sütun.
pub fn cols(s: &Snapshot, range: Range<usize>, from: u64, tab: usize) -> u64 {
    let mut col = from;
    scan(s, range, |_, u, _| {
        col += u.cols_at(col, tab);
        ControlFlow::Continue(())
    });
    col
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rp_text::Buffer;

    fn snap_of(t: &[u8]) -> Snapshot {
        Buffer::from_bytes(t.to_vec()).snapshot()
    }

    #[test]
    fn words() {
        // (metin, başlangıç, sağ, sol)
        let cases = [
            ("foo bar", 0, 4, 0),
            ("foo bar", 4, 7, 0),
            ("foo bar", 6, 7, 4),
            ("a.b", 0, 1, 0),
            ("a.b", 3, 3, 2),
            ("çiçek  x", 0, 9, 0),
            ("a\r\nb", 1, 3, 0),
            ("a\r\nb", 3, 4, 1),
            ("  x", 0, 2, 0),
            ("  x", 2, 3, 0),
        ];
        for (t, p, right, left) in cases {
            let s = snap_of(t.as_bytes());
            assert_eq!(word_right(&s, p), right, "sağ {t:?} {p}");
            assert_eq!(word_left(&s, p), left, "sol {t:?} {p}");
        }
        let s = snap_of(b"foo_1 + bar");
        assert_eq!(word_at(&s, 2), 0..5);
        assert_eq!(word_at(&s, 11), 8..11);
        assert_eq!(word_touching(&s, 5), 0..5);
        assert_eq!(word_touching(&s, 7), 7..7);
    }

    #[test]
    fn crlf_is_one_step() {
        let s = snap_of(b"a\r\nb");
        assert_eq!(next(&s, 1), 3);
        assert_eq!(prev(&s, 3), 1);
        assert_eq!(snap(&s, 2), 1);
        assert_eq!(snap_up(&s, 2), 3);
    }

    #[test]
    fn long_runs_cross_windows() {
        let t = "é".repeat(20_000) + " x";
        let s = snap_of(t.as_bytes());
        assert_eq!(word_right(&s, 0), 40_001);
        assert_eq!(word_left(&s, 40_000), 0);
        assert_eq!(cols(&s, 0..40_000, 0, 4), 20_000);
    }

    fn piece() -> impl Strategy<Value = Vec<u8>> {
        prop_oneof![
            "[a-c .(\t]{1,3}".prop_map(String::into_bytes),
            Just(b"\r\n".to_vec()),
            Just(b"\n".to_vec()),
            Just(b"\r".to_vec()),
            Just(vec![0xff]),
            Just(vec![0xe2, 0x82]),
            Just("e\u{301}".into()),
            Just("👨‍👩‍👧".into()),
            Just("🇹🇷".into()),
            Just("漢".into()),
            Just("\u{301}".into()),
            Just("\u{200b}".into()),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]
        #[test]
        fn walking_is_reversible(parts in prop::collection::vec(piece(), 0..12)) {
            let t = parts.concat();
            let s = snap_of(&t);
            let mut fwd = vec![0];
            while *fwd.last().unwrap() < t.len() {
                let p = *fwd.last().unwrap();
                let n = next(&s, p);
                prop_assert!(n > p);
                prop_assert_eq!(prev(&s, n), p);
                prop_assert_eq!(snap(&s, n), n);
                fwd.push(n);
            }
            for p in 0..=t.len() {
                prop_assert!(fwd.binary_search(&snap(&s, p)).is_ok());
                prop_assert!(fwd.binary_search(&snap_up(&s, p)).is_ok());
                prop_assert!(fwd.binary_search(&word_left(&s, snap(&s, p))).is_ok());
                prop_assert!(fwd.binary_search(&word_right(&s, snap(&s, p))).is_ok());
            }
        }
    }
}
