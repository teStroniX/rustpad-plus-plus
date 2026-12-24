//! Farkları bir taraftan diğerine aktarma.
use super::{Shown, Status, layers, side};
use crate::app::{App, memory_eol};
use crate::i18n::{T, fill, number};
use rp_diff::Hunk;
use rp_text::{Edit, Eol, Selection, Snapshot};
use std::ops::Range;
use std::sync::Arc;

/// Satırların metni, hedefin satır sonlarıyla; son satırın sonu yoktur.
pub fn lines_text(s: &Snapshot, lines: &Range<usize>, eol: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for l in lines.clone() {
        if l > lines.start {
            out.extend_from_slice(eol);
        }
        out.extend(s.read(s.line_range(l).unwrap_or(0..0)));
    }
    out
}

/// `texts[to]` içindeki farklı satırları öbür tarafınkilerle değiştiren düzenleme ve değişen
/// satırların düzenleme içindeki başı.
pub fn edit(texts: &[Snapshot; 2], h: &Hunk, to: usize, eol: &[u8]) -> (Edit, usize) {
    let (dst, src) = (&texts[to], &texts[1 - to]);
    let (old, new) = (side(h, to), side(h, 1 - to));
    let mut insert = lines_text(src, new, eol);
    let start = |l: usize| dst.line_start(l).unwrap_or(dst.len());
    let end = |l: usize| dst.line_range(l).map_or(dst.len(), |r| r.end);
    let at_end = old.end >= dst.line_count();
    let (range, skip) = if !old.is_empty() && !new.is_empty() {
        // Son satırın sonu yerinde kalır.
        (start(old.start)..end(old.end - 1), 0)
    } else if !at_end {
        if !new.is_empty() {
            insert.extend_from_slice(eol);
        }
        (start(old.start)..start(old.end), 0)
    } else {
        // Belgenin sonunda satır sonu öndeki satırla gelir ya da gider.
        let from = old.start.checked_sub(1).map_or(0, end);
        if !new.is_empty() {
            insert.splice(0..0, eol.iter().copied());
        }
        let skip = if new.is_empty() { 0 } else { eol.len() };
        (from..dst.len(), skip)
    };
    (Edit { range, insert }, skip)
}

impl Shown {
    /// Aktarılan farkları çıkarır, hedefteki sonraki satırları kaydırır; sonuç yeniden
    /// karşılaştırmadan da geçerli kalır.
    fn transferred(&mut self, chosen: &[usize], to: usize) {
        let mut gone = vec![false; self.hunks.len()];
        chosen.iter().for_each(|&i| gone[i] = true);
        let mut delta = 0;
        let mut before = Vec::with_capacity(gone.len());
        for (h, gone) in self.hunks.iter().zip(&gone) {
            before.push(delta);
            if *gone {
                delta += side(h, 1 - to).len() as isize - side(h, to).len() as isize;
            }
        }
        let old = std::mem::take(&mut self.hunks);
        let moved = |h: Hunk, i: usize| {
            let shift = |s: usize, r: Range<usize>| match s == to {
                true => r.start.strict_add_signed(before[i])..r.end.strict_add_signed(before[i]),
                false => r,
            };
            Hunk {
                left: shift(0, h.left),
                right: shift(1, h.right),
            }
        };
        let parts = std::mem::take(&mut self.parts).into_iter().filter_map(|p| {
            let i =
                old.partition_point(|h| h.left.start <= p.left.start && h.right.start <= p.right.start) - 1;
            (!gone[i]).then(|| moved(p, i))
        });
        self.parts = parts.collect();
        for (s, inner) in self.inner.iter_mut().enumerate() {
            inner.retain_mut(|w| {
                let i = old.partition_point(|h| side(h, s).start <= w.0) - 1;
                if s == to {
                    w.0 = w.0.strict_add_signed(before[i]);
                }
                !gone[i]
            });
        }
        let kept = old.iter().enumerate().filter(|(i, _)| !gone[*i]);
        self.hunks = kept.map(|(i, h)| moved(h.clone(), i)).collect();
        self.lines[to] = self.lines[to].strict_add_signed(delta);
        self.layers = layers(&self.parts, &self.inner).map(Arc::new);
    }
}

impl App {
    /// Seçimin değdiği farklar; seçim yoksa imlecin üstünde olduğu fark.
    fn chosen_diffs(&self, s: &Shown) -> Vec<usize> {
        if let (Some(tab), Some(doc)) = (self.ws.active_tab(), self.ws.active_doc()) {
            let sel = tab.view.primary();
            let (from, to) = (sel.anchor.min(sel.head), sel.anchor.max(sel.head));
            if from < to {
                let text = doc.buffer.snapshot();
                // Satır başında biten seçim o satırı kapsamaz.
                let (first, last) = (text.line_of(from), text.line_of(to - 1));
                let hit = |h: &Hunk| {
                    let r = side(h, self.ws.focused);
                    if r.is_empty() {
                        first < r.start && r.start <= last
                    } else {
                        r.start <= last && first < r.end
                    }
                };
                let i = s.hunks.partition_point(|h| side(h, self.ws.focused).end < first);
                let near = s.hunks[i..]
                    .iter()
                    .take_while(|h| side(h, self.ws.focused).start <= last);
                let hits: Vec<_> = near
                    .enumerate()
                    .filter(|(_, h)| hit(h))
                    .map(|(k, _)| i + k)
                    .collect();
                if !hits.is_empty() {
                    return hits;
                }
            }
        }
        match self.compare_status() {
            Status::Differs(Some(i), _) => vec![i],
            _ => vec![],
        }
    }

    /// Farkı (veya hepsini) sağa ya da sola aktarır. Tek adımda geri alınır; odak değişen tarafa
    /// geçer ki geri alma ve kaydetme ona uygulansın.
    pub fn copy_diff(&mut self, right: bool, all: bool) {
        if !self.is_comparing() {
            return;
        }
        let want = self.compare_wanted();
        let Some(c) = &self.compare else { return };
        // Sonuç eski metne aitse satır numaraları tutmaz.
        let Some(s) = c.shown.as_ref().filter(|s| Some(s.of) == want) else {
            return self.toasts.info(self.t(T::Comparing));
        };
        let chosen = if all {
            (0..s.hunks.len()).collect()
        } else {
            self.chosen_diffs(s)
        };
        if chosen.is_empty() {
            let text = if s.hunks.is_empty() {
                T::CompareSame
            } else {
                T::NoDiffHere
            };
            return self.toasts.info(self.t(text));
        }
        let to = right as usize;
        let texts = c.docs.map(|d| self.ws.docs[&d].buffer.snapshot());
        let eol = match memory_eol(self.ws.docs[&c.docs[to]].format.eol) {
            Eol::CrLf => &b"\r\n"[..],
            _ => b"\n",
        };
        let edits: Vec<_> = chosen
            .iter()
            .map(|&i| edit(&texts, &s.hunks[i], to, eol))
            .collect();
        // İmleç, kullanıcının baktığı yere en yakın aktarılan farka konur.
        let at = self.caret_line();
        let near = chosen.partition_point(|&i| side(&s.hunks[i], self.ws.focused).start <= at);
        let near = near.saturating_sub(1);
        let grown = |e: &Edit| e.insert.len() as isize - e.range.len() as isize;
        let delta: isize = edits[..near].iter().map(|(e, _)| grown(e)).sum();
        let caret = (edits[near].0.range.start + edits[near].1).strict_add_signed(delta);
        let edits: Vec<_> = edits.into_iter().map(|(e, _)| e).collect();

        self.ws.focused = to;
        self.show_active();
        if !self.apply_edits(&edits, vec![Selection::caret(caret)]) {
            return;
        }
        let want = self.compare_wanted();
        if let Some(c) = &mut self.compare {
            (c.at, c.scroll) = (None, None);
            if let Some(s) = &mut c.shown {
                s.transferred(&chosen, to);
                // Fark kalmadıysa satır sonları için yeniden karşılaştırılır.
                if let Some(want) = want.filter(|_| !s.hunks.is_empty()) {
                    s.of = want;
                }
            }
        }
        if chosen.len() > 1 {
            let text = fill(self.t(T::DiffsCopied), &[&number(chosen.len())]);
            self.toasts.info(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::Wanted;
    use crate::documents::{DocId, DocKey};
    use rp_diff::{Options, compare};
    use rp_text::Buffer;

    fn shown(texts: &[Snapshot; 2]) -> Shown {
        let c = compare(&texts[0], &texts[1], Options::default());
        let key = DocKey {
            id: DocId(0),
            generation: 0,
            revision: 0,
        };
        Shown {
            of: Wanted {
                keys: [key; 2],
                options: Options::default(),
            },
            layers: layers(&c.parts, &c.inner).map(Arc::new),
            hunks: c.hunks,
            parts: c.parts,
            inner: c.inner,
            lines: texts.each_ref().map(|s| s.line_count()),
            eol_differs: false,
        }
    }

    /// Rastgele metinlerde bir farkı, sonra kalanların hepsini aktarır.
    #[test]
    fn copied_differences_disappear_and_the_rest_stays_valid() {
        let mut x = 7u64;
        let mut next = |n: u64| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (x >> 33) % n
        };
        for round in 0..3000 {
            let mut texts = [0, 1].map(|_| {
                let lines = (0..next(9)).map(|_| ["", "a", "b", "c = 1", "c = 2", "son"][next(6) as usize]);
                let t = lines.collect::<Vec<_>>().join("\n");
                Buffer::from_bytes(t.into_bytes()).snapshot()
            });
            let mut s = shown(&texts);
            let to = round % 2;
            while !s.hunks.is_empty() {
                let one = next(s.hunks.len() as u64) as usize;
                let chosen = if next(3) == 0 {
                    (0..s.hunks.len()).collect()
                } else {
                    vec![one]
                };
                let edits: Vec<_> = chosen
                    .iter()
                    .map(|&i| edit(&texts, &s.hunks[i], to, b"\n").0)
                    .collect();
                let mut b = Buffer::from_bytes(texts[to].read(0..texts[to].len()));
                b.edit(&edits, &[], &[], false).unwrap();
                texts[to] = b.snapshot();
                s.transferred(&chosen, to);
                assert_eq!(s.lines, texts.each_ref().map(|t| t.line_count()));
                // Farkların dışındaki satırlar karşılıklı ve aynıdır.
                let line = |i: usize, l: usize| texts[i].read(texts[i].line_range(l).unwrap());
                let (mut l, mut r) = (0, 0);
                let rest = s.lines[0]..s.lines[0];
                let last = Hunk {
                    left: rest,
                    right: s.lines[1]..s.lines[1],
                };
                for h in s.hunks.iter().chain([&last]) {
                    assert_eq!(h.left.start - l, h.right.start - r);
                    for k in 0..h.left.start - l {
                        assert_eq!(line(0, l + k), line(1, r + k));
                    }
                    (l, r) = (h.left.end, h.right.end);
                }
                assert!(
                    s.parts
                        .iter()
                        .all(|p| p.left.end <= s.lines[0] && p.right.end <= s.lines[1])
                );
                for i in [0, 1] {
                    assert!(s.inner[i].iter().all(|(l, r)| r.end <= line(i, *l).len()));
                }
            }
            let [a, b] = texts.each_ref().map(|t| t.read(0..t.len()));
            assert_eq!(a, b);
        }
    }
}
