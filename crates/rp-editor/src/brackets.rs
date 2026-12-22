//! Sınırlı taramayla parantez eşleme.
use rp_text::Snapshot;

/// Çizim için tek yönde taranacak en fazla bayt.
pub const PAINT_LIMIT: usize = 256 * 1024;
/// Komut için.
pub const JUMP_LIMIT: usize = 64 << 20;

#[derive(Default)]
pub struct BracketCache {
    key: Option<(u64, usize)>,
    pair: Option<(usize, usize)>,
}

impl BracketCache {
    pub fn get(&mut self, s: &Snapshot, head: usize) -> Option<(usize, usize)> {
        let key = Some((s.revision(), head));
        if self.key != key {
            self.key = key;
            self.pair = find(s, head, PAINT_LIMIT);
        }
        self.pair
    }
}

/// İmlecin sağındaki, yoksa solundaki parantez ve eşi.
pub fn find(s: &Snapshot, pos: usize, limit: usize) -> Option<(usize, usize)> {
    [Some(pos), pos.checked_sub(1)]
        .into_iter()
        .flatten()
        .find_map(|p| {
            let b = s.byte_at(p)?;
            let i = b"([{)]}".iter().position(|x| *x == b)?;
            let other = b")]}([{"[i];
            let q = if i < 3 {
                forward(s, p, b, other, limit)
            } else {
                backward(s, p, b, other, limit)
            }?;
            Some((p, q))
        })
}

fn forward(s: &Snapshot, p: usize, open: u8, close: u8, limit: usize) -> Option<usize> {
    let (mut at, mut depth) = (p + 1, 1usize);
    for c in s.chunks(at..at.saturating_add(limit)) {
        for i in memchr::memchr2_iter(open, close, c) {
            depth = if c[i] == open { depth + 1 } else { depth - 1 };
            if depth == 0 {
                return Some(at + i);
            }
        }
        at += c.len();
    }
    None
}

fn backward(s: &Snapshot, p: usize, close: u8, open: u8, limit: usize) -> Option<usize> {
    let (mut end, stop, mut depth) = (p, p.saturating_sub(limit), 1usize);
    while end > stop {
        let start = end.saturating_sub(64 * 1024).max(stop);
        let buf = s.read(start..end);
        for i in memchr::memrchr2_iter(open, close, &buf) {
            depth = if buf[i] == close { depth + 1 } else { depth - 1 };
            if depth == 0 {
                return Some(start + i);
            }
        }
        end = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    #[test]
    fn table() {
        let s = Buffer::from_bytes(b"f(a[1], (b)) }".to_vec()).snapshot();
        for (p, want) in [
            (1, Some((1, 11))),
            (2, Some((1, 11))),
            (3, Some((3, 5))),
            (12, Some((11, 1))),
            (13, None),
            (7, None),
        ] {
            assert_eq!(find(&s, p, 100), want, "{p}");
        }
        assert_eq!(find(&s, 1, 5), None);
        let big = Buffer::from_bytes([b"(".to_vec(), vec![b'x'; 200_000], b")".to_vec()].concat()).snapshot();
        assert_eq!(find(&big, 200_002, PAINT_LIMIT), Some((200_001, 0)));
    }
}
