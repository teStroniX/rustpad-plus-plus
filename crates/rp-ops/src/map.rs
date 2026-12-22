//! Konumların düzenlemeler boyunca taşınması ve düzenleme listesinin sadeleştirilmesi.
use crate::lines::Outcome;
use crate::merge::{MAX_EDITS, Merger};
use rp_text::{Edit, Selection, Snapshot};
use std::collections::HashSet;
use std::ops::Range;

/// Belgedeki bir değişikliğin yeri.
pub(crate) trait Span {
    fn range(&self) -> Range<usize>;
}

impl Span for Edit {
    fn range(&self) -> Range<usize> {
        self.range.clone()
    }
}

pub(crate) struct Mapper<'a, E> {
    edits: &'a [E],
    /// `shift[i]`: ilk `i` düzenlemenin toplam uzunluk farkı.
    shift: Vec<isize>,
}

impl<'a> Mapper<'a, Edit> {
    pub fn new(edits: &'a [Edit]) -> Self {
        Self::with(edits, |e| e.insert.len())
    }
}

impl<'a, E: Span> Mapper<'a, E> {
    /// `added`, her öğe için sırayla bir kez çağrılır.
    fn with(edits: &'a [E], mut added: impl FnMut(&E) -> usize) -> Self {
        let mut shift = Vec::with_capacity(edits.len() + 1);
        let mut sum = 0;
        shift.push(0);
        for e in edits {
            sum += added(e) as isize - e.range().len() as isize;
            shift.push(sum);
        }
        Self { edits, shift }
    }

    /// Değiştirilen aralığın içindeki konum aralığın başına gider. `after`, tam konuma
    /// yapılan eklemenin arkasına geçer.
    pub fn pos(&self, pos: usize, after: bool) -> usize {
        let i = self.edits.partition_point(|e| {
            let r = e.range();
            r.end < pos || (r.end == pos && (after || !r.is_empty()))
        });
        let old = self.edits.get(i).map_or(pos, |e| pos.min(e.range().start));
        (old as isize + self.shift[i]) as usize
    }

    pub fn selections(&self, sels: &[Selection], caret_after: bool) -> Vec<Selection> {
        sels.iter()
            .map(|x| {
                let after = caret_after && x.is_empty();
                Selection {
                    anchor: self.pos(x.anchor, after),
                    head: self.pos(x.head, after),
                }
            })
            .collect()
    }
}

/// Aynı seçimlerin sonuncusunu bırakır; son öğe birincil seçimdir.
pub(crate) fn dedup(sels: Vec<Selection>) -> Vec<Selection> {
    let mut seen = HashSet::new();
    let mut out: Vec<_> = sels
        .into_iter()
        .rev()
        .filter(|x| seen.insert((x.anchor, x.head)))
        .collect();
    out.reverse();
    out
}

/// Dev belgede milyonlarca küçük düzenleme, metni kopyalamaktan pahalıdır; yakınları birleştirir.
pub(crate) fn coalesce(s: &Snapshot, edits: Vec<Edit>) -> Vec<Edit> {
    if edits.len() <= MAX_EDITS {
        return edits;
    }
    let mut m = Merger::new(s, 0);
    for e in edits {
        m.push(e.range, &e.insert);
    }
    m.finish()
}

/// Çok sayıda küçük değişiklik. Eklenen metin tek arabellektedir, satır başına bellek ayrılmaz.
#[derive(Default)]
pub(crate) struct Small {
    items: Vec<SmallEdit>,
    text: Vec<u8>,
}

struct SmallEdit {
    start: usize,
    end: usize,
    /// Metnin arabellekteki sonu; başı önceki öğenin sonudur.
    text_end: usize,
}

impl Span for SmallEdit {
    fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

impl Small {
    pub fn delete(&mut self, range: Range<usize>) {
        self.replace(range, |_| {});
    }

    /// `write`, eklenecek metni arabelleğin sonuna yazar.
    pub fn replace(&mut self, range: Range<usize>, write: impl FnOnce(&mut Vec<u8>)) {
        write(&mut self.text);
        self.items.push(SmallEdit {
            start: range.start,
            end: range.end,
            text_end: self.text.len(),
        });
    }

    pub fn finish(self, s: &Snapshot, sels: &[Selection], caret_after: bool) -> Outcome {
        let mut last = 0;
        let sels = Mapper::with(&self.items, |e| {
            e.text_end - std::mem::replace(&mut last, e.text_end)
        })
        .selections(sels, caret_after);
        let max = if self.items.len() > MAX_EDITS {
            0
        } else {
            MAX_EDITS
        };
        let mut m = Merger::new(s, max);
        let mut from = 0;
        for e in &self.items {
            m.push(e.range(), &self.text[from..e.text_end]);
            from = e.text_end;
        }
        (m.finish(), sels)
    }
}
