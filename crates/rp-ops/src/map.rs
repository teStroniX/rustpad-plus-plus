//! Konumların düzenlemeler boyunca taşınması ve düzenleme listesinin sadeleştirilmesi.
use rp_text::{Edit, Selection, Snapshot};
use std::collections::HashSet;

/// Bu sayıdan çok düzenleme, yakın olanlar birleştirilerek azaltılır.
pub(crate) const MAX_EDITS: usize = 20_000;
const MERGE_GAP: usize = 256;
const MERGE_SIZE: usize = 1 << 20;

pub(crate) struct Mapper<'a> {
    edits: &'a [Edit],
    /// `shift[i]`: ilk `i` düzenlemenin toplam uzunluk farkı.
    shift: Vec<isize>,
}

impl<'a> Mapper<'a> {
    pub fn new(edits: &'a [Edit]) -> Self {
        let mut shift = vec![0];
        let mut sum = 0;
        for e in edits {
            sum += e.insert.len() as isize - e.range.len() as isize;
            shift.push(sum);
        }
        Self { edits, shift }
    }

    /// Değiştirilen aralığın içindeki konum aralığın başına gider. `after`, tam konuma
    /// yapılan eklemenin arkasına geçer.
    pub fn pos(&self, pos: usize, after: bool) -> usize {
        let i = self
            .edits
            .partition_point(|e| e.range.end < pos || (e.range.end == pos && (after || !e.range.is_empty())));
        let old = self.edits.get(i).map_or(pos, |e| pos.min(e.range.start));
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
pub(crate) fn coalesce(s: &Snapshot, edits: Vec<Edit>, max: usize) -> Vec<Edit> {
    if edits.len() <= max {
        return edits;
    }
    let mut out: Vec<Edit> = vec![];
    for e in edits {
        match out.last_mut() {
            Some(p) if e.range.start - p.range.end <= MERGE_GAP && p.insert.len() < MERGE_SIZE => {
                for c in s.chunks(p.range.end..e.range.start) {
                    p.insert.extend_from_slice(c);
                }
                p.insert.extend_from_slice(&e.insert);
                p.range.end = e.range.end;
            }
            _ => out.push(e),
        }
    }
    out
}
