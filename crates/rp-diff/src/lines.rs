//! Satır dizilerinin farkı. İki tarafta da bir kez geçen satırlar çapa olur (patience); Myers yalnızca
//! çapaların arasında çalışır. Böylece çok sayıda dağınık farkta da süre satır sayısıyla orantılıdır.
use crate::Hunk;
use imara_diff::{Algorithm, Diff, InternedInput, Token};

/// Çapasız bölümde Myers'a bir kerede verilen satır.
const WINDOW: usize = if cfg!(all(test, debug_assertions)) {
    16
} else {
    8192
};

pub fn diff(input: &InternedInput<u64>) -> Vec<Hunk> {
    let (a, b) = (&input.before[..], &input.after[..]);
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let rest = a[head..].iter().rev().zip(b[head..].iter().rev());
    let tail = rest.take_while(|(x, y)| x == y).count();
    let (end_a, end_b) = (a.len() - tail, b.len() - tail);
    let n = input.interner.num_tokens() as usize;

    let mut m = Between {
        a,
        b,
        seen: vec![0; n],
        part: 0,
        d: Diff::default(),
        out: vec![],
    };
    let (mut i, mut j) = (head, head);
    let anchors = anchors(&a[head..end_a], &b[head..end_b], n);
    let anchors = anchors.into_iter().map(|(x, y)| (x + head, y + head));
    for (x, y) in anchors.chain([(end_a, end_b)]) {
        m.run(i, j, x, y);
        (i, j) = (x + 1, y + 1);
    }
    slide(a, b, m.out)
}

/// Çapalar arasını karşılaştırır.
struct Between<'a> {
    a: &'a [Token],
    b: &'a [Token],
    /// Satırın sol tarafta en son görüldüğü parça.
    seen: Vec<u32>,
    part: u32,
    d: Diff,
    out: Vec<Hunk>,
}

impl Between<'_> {
    fn push(&mut self, i: usize, j: usize, x: usize, y: usize) {
        if i < x || j < y {
            self.out.push(Hunk {
                left: i..x,
                right: j..y,
            });
        }
    }

    fn has_common(&mut self, i: usize, j: usize, x: usize, y: usize) -> bool {
        self.part += 1;
        for t in &self.a[i..x] {
            self.seen[t.0 as usize] = self.part;
        }
        self.b[j..y].iter().any(|t| self.seen[t.0 as usize] == self.part)
    }

    fn run(&mut self, mut i: usize, mut j: usize, x: usize, y: usize) {
        if !self.has_common(i, j, x, y) {
            return self.push(i, j, x, y);
        }
        // Çapasız, çok yinelenen büyük bölüm: Myers karesel yavaşlamasın diye pencere kaydırılır.
        while (x - i).max(y - j) > WINDOW * 2 && i < x && j < y {
            let (p, q) = ((i + WINDOW).min(x), (j + WINDOW).min(y));
            let from = self.out.len();
            self.myers(i, j, p, q);
            // Pencerenin son çeyreği güvenilmezdir; oradaki ilk farktan sonrası yeniden bakılır.
            let safe = |h: &Hunk| h.left.start < i + WINDOW / 4 * 3 && h.right.start < j + WINDOW / 4 * 3;
            let keep = from + self.out[from..].partition_point(safe);
            // İlerleme en az bir farkla sağlanır.
            let keep = keep.max(from + 1).min(self.out.len());
            let next = self.out.get(keep).map(|h| (h.left.start, h.right.start));
            self.out.truncate(keep);
            (i, j) = next.unwrap_or_else(|| match self.out[from..].last() {
                Some(h) => (h.left.end, h.right.end),
                None => (p, q),
            });
        }
        if i < x && j < y {
            self.myers(i, j, x, y);
        } else {
            self.push(i, j, x, y);
        }
    }

    fn myers(&mut self, i: usize, j: usize, x: usize, y: usize) {
        let (a, b) = (&self.a[i..x], &self.b[j..y]);
        // Myers satır numaralarına dayalı tablo tutmaz; son değer kullanılmaz.
        self.d.compute_with(Algorithm::Myers, a, b, 0);
        self.out.extend(self.d.hunks().map(|h| Hunk {
            left: i + h.before.start as usize..i + h.before.end as usize,
            right: j + h.after.start as usize..j + h.after.end as usize,
        }));
    }
}

/// İki tarafta da tam bir kez geçen satırların, sırası iki tarafta da aynı olan en uzun dizisi.
fn anchors(a: &[Token], b: &[Token], n: usize) -> Vec<(usize, usize)> {
    const NONE: u32 = u32::MAX;
    const MANY: u32 = u32::MAX - 1;
    let once = |t: &[Token]| {
        let mut at = vec![NONE; n];
        for (i, t) in t.iter().enumerate() {
            let p = &mut at[t.0 as usize];
            *p = if *p == NONE { i as u32 } else { MANY };
        }
        at
    };
    let (in_a, in_b) = (once(a), once(b));
    let pairs: Vec<(u32, u32)> = (a.iter().enumerate())
        .filter(|(_, t)| in_a[t.0 as usize] < MANY && in_b[t.0 as usize] < MANY)
        .map(|(i, t)| (i as u32, in_b[t.0 as usize]))
        .collect();
    // En uzun artan alt dizi: `ends[k]`, k+1 uzunluklu dizinin en küçük sonu.
    let mut ends: Vec<u32> = vec![];
    let mut prev = vec![NONE; pairs.len()];
    for (k, p) in pairs.iter().enumerate() {
        let i = ends.partition_point(|&e| pairs[e as usize].1 < p.1);
        if i > 0 {
            prev[k] = ends[i - 1];
        }
        if i == ends.len() {
            ends.push(k as u32);
        } else {
            ends[i] = k as u32;
        }
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied().unwrap_or(NONE);
    while at != NONE {
        let p = pairs[at as usize];
        out.push((p.0 as usize, p.1 as usize));
        at = prev[at as usize];
    }
    out.reverse();
    out
}

/// Tek taraflı farkları olabildiğince aşağı kaydırır (`}` gibi yinelenen satırlarda doğal görünür) ve
/// birbirine değenleri birleştirir.
fn slide(a: &[Token], b: &[Token], hunks: Vec<Hunk>) -> Vec<Hunk> {
    let mut out: Vec<Hunk> = Vec::with_capacity(hunks.len());
    let mut it = hunks.into_iter().peekable();
    while let Some(mut h) = it.next() {
        loop {
            if let Some(n) = it.next_if(|n| n.left.start == h.left.end && n.right.start == h.right.end) {
                h.left.end = n.left.end;
                h.right.end = n.right.end;
                continue;
            }
            let (t, r) = match (h.left.is_empty(), h.right.is_empty()) {
                (true, false) => (b, &h.right),
                (false, true) => (a, &h.left),
                _ => break,
            };
            // Sonraki farkla arada her zaman ortak satır olduğundan iki taraf birlikte ilerler.
            if h.left.end >= a.len() || h.right.end >= b.len() || t[r.start] != t[r.end] {
                break;
            }
            for r in [&mut h.left, &mut h.right] {
                *r = r.start + 1..r.end + 1;
            }
        }
        out.push(h);
    }
    out
}
