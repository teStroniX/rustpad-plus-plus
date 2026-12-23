use crate::adds::{AddStore, AddWriter};
use crate::source::{Data, SourceHandle};
use crate::tree::{self, Ctx, Op, Piece, Tree};
use std::mem::MaybeUninit;
use std::ops::Range;
use std::sync::Arc;

/// `range` baytlarını `insert` ile değiştirir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EditError {
    /// Satır indeksi henüz tamamlanmadı; belge bu sırada salt okunurdur.
    #[error("dosya hâlâ indeksleniyor")]
    NotReady,
    #[error("düzenlemeler sıralı, çakışmayan ve belge sınırları içinde olmalı")]
    InvalidEdits,
}

/// Geri al/yinele sonucu. `edits`, işlemden önceki belge koordinatlarındadır.
#[derive(Clone, Debug)]
pub struct UndoOutcome {
    pub edits: Vec<Edit>,
    pub selections: Vec<Selection>,
}

/// Belgenin değişmez, ucuz kopyalanan görüntüsü.
#[derive(Clone)]
pub struct Snapshot {
    src: Arc<SourceHandle>,
    adds: Arc<AddStore>,
    root: Root,
    revision: u64,
}

#[derive(Clone)]
enum Root {
    /// Hiç düzenlenmemiş belge: doğrudan kaynak. İndeks ilerlemesi canlı görünür.
    Whole,
    Tree(Tree),
}

impl Snapshot {
    fn cx(&self) -> Ctx<'_> {
        Ctx {
            src: &self.src,
            adds: &self.adds,
        }
    }
    #[cfg(test)]
    pub(crate) fn finish_index(&self) {
        self.src.scan_rest();
    }
    /// Ağaç değişmezlerini doğrular.
    #[cfg(test)]
    pub(crate) fn check_tree(&self) {
        if let Root::Tree(t) = &self.root {
            tree::check(t);
        }
    }
    pub fn len(&self) -> usize {
        match &self.root {
            Root::Whole => self.src.bytes().len(),
            Root::Tree(t) => t.as_ref().map_or(0, |n| n.bytes),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Her içerik değişiminde değişir.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Aralığı kopyasız parçalar halinde verir. Parçalar UTF-8 karakterini bölebilir.
    /// Sınır dışı aralık belge uzunluğuna kırpılır.
    pub fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]> + '_ {
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        let (whole, tree) = match &self.root {
            Root::Whole => (&self.src.bytes()[start..end], None),
            Root::Tree(t) => (&[][..], Some(tree::chunks(self.cx(), t, start..end))),
        };
        std::iter::once(whole)
            .filter(|c| !c.is_empty())
            .chain(tree.into_iter().flatten())
    }
    pub fn read(&self, range: Range<usize>) -> Vec<u8> {
        let end = range.end.min(self.len());
        let mut out = Vec::with_capacity(end.saturating_sub(range.start));
        self.chunks(range).for_each(|c| out.extend_from_slice(c));
        out
    }
    pub fn byte_at(&self, pos: usize) -> Option<u8> {
        self.chunks(pos..pos.checked_add(1)?).next().map(|c| c[0])
    }
    /// İndeks tamamlandı mı? `false` iken satır sayısı yalnızca şimdiye kadar bilinendir.
    pub fn index_ready(&self) -> bool {
        self.src.ready()
    }
    /// İndeksleme ilerlemesi, 0.0..=1.0.
    pub fn index_progress(&self) -> f32 {
        self.src.progress()
    }
    /// Bilinen satır sayısı; en az 1. Satırlar `\n` ile ayrılır (CR-only dosyalar açılışta LF'e çevrilir).
    pub fn line_count(&self) -> usize {
        1 + match &self.root {
            Root::Whole => self.src.known_prefix().1,
            Root::Tree(t) => t.as_ref().map_or(0, |n| n.newlines),
        }
    }
    /// Satırın başlangıç ofseti; satır yoksa veya henüz indekslenmediyse `None`.
    pub fn line_start(&self, line: usize) -> Option<usize> {
        if line == 0 {
            return Some(0);
        }
        match &self.root {
            Root::Whole => (line <= self.src.known_prefix().1).then(|| self.src.select(line)),
            Root::Tree(t) => tree::after_newline(self.cx(), t, line),
        }
    }
    /// Ofseti içeren satır (0 tabanlı). Henüz indekslenmeyen konumda bilinen son satır.
    pub fn line_of(&self, offset: usize) -> usize {
        match &self.root {
            Root::Whole => {
                let (known, newlines) = self.src.known_prefix();
                if offset >= known {
                    newlines
                } else {
                    self.src.rank(offset)
                }
            }
            Root::Tree(t) => tree::newlines_before(self.cx(), t, offset),
        }
    }
    /// Satırın içeriği; sondaki `\n` veya `\r\n` hariç. İndeks sürerken bilinen son satır,
    /// indekslenmiş bölümün sonunda biter.
    pub fn line_range(&self, line: usize) -> Option<Range<usize>> {
        // Bilinen önek bu sırada büyüyebilir; son satırın sonu için eski değer okunur.
        let known_end = match &self.root {
            Root::Whole => self.src.known_prefix().0,
            Root::Tree(_) => self.len(),
        };
        let start = self.line_start(line)?;
        let Some(next) = self.line_start(line + 1) else {
            return Some(start..known_end.max(start));
        };
        // Eşlenen dosya dışarıdan değiştiyse `next` bir `\n` sonrasını göstermeyebilir.
        let next = next.max(start);
        let mut end = next;
        if end > start && self.byte_at(end - 1) == Some(b'\n') {
            end -= 1;
        }
        if end > start && self.byte_at(end - 1) == Some(b'\r') {
            end -= 1;
        }
        Some(start..end)
    }
}

/// `before` koordinatlarında bir değişiklik. Metin kopyalanmaz; silinen `before`,
/// eklenen `after` görüntüsünden okunur.
#[derive(Clone, Copy)]
struct Change {
    start: usize,
    end: usize,
    inserted: usize,
}

/// Adımın birleştirme türü.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Other,
    Typing,
    /// Tek silmede yön belli değildir.
    Delete(Option<Direction>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Backspace,
    Forward,
}

struct UndoStep {
    before: Snapshot,
    after: Snapshot,
    changes: Vec<Change>,
    sel_before: Vec<Selection>,
    sel_after: Vec<Selection>,
    kind: Kind,
}

/// Tek karakter silme sayılan en büyük uzunluk (birleşik emoji dahil).
const MAX_TYPED_DELETE: usize = 64;

/// Düzenlenebilir belge ve geri alma geçmişi.
pub struct Buffer {
    snap: Snapshot,
    adds: AddWriter,
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    saved_revision: u64,
    next_revision: u64,
    /// Geri al/yinele sonrası yeni yazma önceki adıma katılmaz.
    sealed: bool,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::from_bytes(Vec::new())
    }
}

impl Buffer {
    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self::from_source(SourceHandle::indexed(Data::Mem(data)))
    }
    pub(crate) fn from_source(src: SourceHandle) -> Self {
        let adds = AddWriter::new();
        Self {
            snap: Snapshot {
                src: Arc::new(src),
                adds: adds.store().clone(),
                root: Root::Whole,
                revision: 0,
            },
            adds,
            undo: vec![],
            redo: vec![],
            saved_revision: 0,
            next_revision: 1,
            sealed: false,
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snap.clone()
    }
    /// Düzenlemeleri tek geri alma adımı olarak uygular. Aralıklar düzenleme öncesi
    /// koordinatlardadır; artan sıralı ve çakışmasız olmalıdır (bitişik olabilir).
    /// `coalesce` ise uygun olduğunda önceki adımla birleştirilir (ardışık yazma).
    pub fn edit(
        &mut self,
        edits: &[Edit],
        sel_before: &[Selection],
        sel_after: &[Selection],
        coalesce: bool,
    ) -> Result<(), EditError> {
        if !self.snap.index_ready() {
            return Err(EditError::NotReady);
        }
        let mut last = 0;
        for e in edits {
            if e.range.start < last || e.range.end < e.range.start || e.range.end > self.snap.len() {
                return Err(EditError::InvalidEdits);
            }
            last = e.range.end;
        }
        if edits.is_empty() {
            return Ok(());
        }
        let kind = if coalesce {
            self.kind_of(edits)
        } else {
            Kind::Other
        };

        let mut pieces: Vec<Piece> = Vec::new();
        let mut ops: Vec<Op> = Vec::with_capacity(edits.len());
        for (i, e) in edits.iter().enumerate() {
            // Tümünü değiştirmede aynı metin depoya bir kez yazılır.
            let ins = if i > 0 && edits[i - 1].insert == e.insert {
                ops[i - 1].ins.clone()
            } else {
                let from = pieces.len();
                self.adds.append(&e.insert, &mut pieces);
                from..pieces.len()
            };
            ops.push(Op {
                start: e.range.start,
                end: e.range.end,
                ins,
            });
        }
        let whole;
        let old = match &self.snap.root {
            Root::Tree(t) => t,
            Root::Whole => {
                whole = tree::whole(&self.snap.src);
                &whole
            }
        };
        let root = tree::apply(self.snap.cx(), old, &ops, &pieces);
        let after = Snapshot {
            root: Root::Tree(root),
            revision: self.next_revision,
            ..self.snap.clone()
        };
        self.next_revision += 1;
        let before = std::mem::replace(&mut self.snap, after.clone());
        self.redo.clear();

        if let (false, Some(step)) = (self.sealed, self.undo.last_mut())
            // Sonucu kaydedilmiş sürüm olan adım büyütülmez; yoksa o sürüme dönülemez.
            && step.after.revision != self.saved_revision
            && step.sel_after == sel_before
            && let Some(kind) = merge(&mut step.changes, step.kind, edits, kind)
        {
            step.kind = kind;
            step.after = after;
            step.sel_after = sel_after.to_vec();
            return Ok(());
        }
        self.sealed = false;
        self.undo.push(UndoStep {
            before,
            after,
            changes: edits
                .iter()
                .map(|e| Change {
                    start: e.range.start,
                    end: e.range.end,
                    inserted: e.insert.len(),
                })
                .collect(),
            sel_before: sel_before.to_vec(),
            sel_after: sel_after.to_vec(),
            kind,
        });
        Ok(())
    }
    /// Belgenin sonuna, geri alma adımı oluşturmadan ekler: dosyaya başka bir programın yazdıkları.
    /// Geçmiş silinir; temiz belge temiz kalır.
    pub fn append(&mut self, bytes: Vec<u8>) -> Result<Edit, EditError> {
        let clean = !self.is_dirty();
        let end = self.snap.len();
        let e = Edit {
            range: end..end,
            insert: bytes,
        };
        self.edit(std::slice::from_ref(&e), &[], &[], false)?;
        self.undo.clear();
        self.redo.clear();
        if clean {
            self.saved_revision = self.snap.revision;
        }
        Ok(e)
    }
    /// Sonraki düzenleme öncekine katılmaz. Dönen işaret `join_steps`e verilir.
    pub fn seal(&mut self) -> usize {
        self.sealed = true;
        self.undo.len()
    }
    /// `mark`tan sonraki adımları tek geri alma adımı yapar.
    pub fn join_steps(&mut self, mark: usize) {
        self.sealed = true;
        if self.undo.len() < mark + 2 {
            return;
        }
        let mut steps: Vec<_> = self.undo.drain(mark..).collect();
        let changes = steps.iter_mut().map(|s| std::mem::take(&mut s.changes));
        let changes = join_all(changes.collect());
        let (Some(last), Some(first)) = (steps.pop(), steps.into_iter().next()) else {
            return;
        };
        self.undo.push(UndoStep {
            before: first.before,
            after: last.after,
            changes,
            sel_before: first.sel_before,
            sel_after: last.sel_after,
            kind: Kind::Other,
        });
    }
    /// Tüm imleçlerde aynı iş (yazma veya silme) yapılıyorsa o tür, değilse `Other`.
    fn kind_of(&self, edits: &[Edit]) -> Kind {
        let has_eol = |b: &[u8]| memchr::memchr2(b'\n', b'\r', b).is_some();
        let typing = |e: &Edit| !e.insert.is_empty() && !has_eol(&e.insert);
        let delete = |e: &Edit| {
            e.insert.is_empty()
                && (1..=MAX_TYPED_DELETE).contains(&e.range.len())
                && !self.snap.chunks(e.range.clone()).any(has_eol)
        };
        if edits.iter().all(typing) {
            Kind::Typing
        } else if edits.iter().all(delete) {
            Kind::Delete(None)
        } else {
            Kind::Other
        }
    }
    pub fn undo(&mut self) -> Option<UndoOutcome> {
        let step = self.undo.pop()?;
        self.sealed = true;
        let edits = outcome(&step.changes, &step.before, true);
        self.snap = step.before.clone();
        let selections = step.sel_before.clone();
        self.redo.push(step);
        Some(UndoOutcome { edits, selections })
    }
    pub fn redo(&mut self) -> Option<UndoOutcome> {
        let step = self.redo.pop()?;
        self.sealed = true;
        let edits = outcome(&step.changes, &step.after, false);
        self.snap = step.after.clone();
        let selections = step.sel_after.clone();
        self.undo.push(step);
        Some(UndoOutcome { edits, selections })
    }
    #[cfg(test)]
    pub(crate) fn undo_len(&self) -> usize {
        self.undo.len()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn is_dirty(&self) -> bool {
        self.snap.revision != self.saved_revision
    }
    /// Verilen sürümü "kaydedilmiş" sayar. Kaydetme sürerken yapılan düzenlemeler kirli kalır.
    pub fn mark_saved(&mut self, revision: u64) {
        self.saved_revision = revision;
    }
}

/// Artan sıralı aralıkları, her seferinde ağaca baştan inmeden okur.
struct Reader<'a, I> {
    snap: &'a Snapshot,
    open: fn(&'a Snapshot, usize) -> I,
    chunks: I,
    chunk: &'a [u8],
    /// `chunk`ın belgedeki başlangıcı.
    base: usize,
}

/// Aranan yere bu kadar parçada varılamazsa ağaçtan yeniden inilir.
const READER_STEPS: usize = 32;

fn chunks_from(snap: &Snapshot, pos: usize) -> impl Iterator<Item = &[u8]> {
    snap.chunks(pos..snap.len())
}

impl<'a, I: Iterator<Item = &'a [u8]>> Reader<'a, I> {
    fn new(snap: &'a Snapshot, open: fn(&'a Snapshot, usize) -> I, pos: usize) -> Self {
        Self {
            snap,
            open,
            chunks: open(snap, pos),
            chunk: &[],
            base: pos,
        }
    }
    /// `range` öncekilerden geride olmamalı.
    fn read(&mut self, range: Range<usize>) -> Vec<u8> {
        let mut out = Vec::with_capacity(range.len());
        let (mut pos, mut steps) = (range.start, 0);
        while pos < range.end {
            let end = self.base + self.chunk.len();
            if pos < end {
                let stop = range.end.min(end);
                out.extend_from_slice(&self.chunk[pos - self.base..stop - self.base]);
                pos = stop;
                continue;
            }
            self.base = end;
            if out.is_empty() && steps == READER_STEPS {
                self.chunks = (self.open)(self.snap, pos);
                self.base = pos;
            }
            steps += 1;
            match self.chunks.next() {
                Some(c) => self.chunk = c,
                None => break,
            }
        }
        out
    }
}

/// Geri alma (`undo`) veya yineleme düzenlemeleri. Metin, dönülen `target` görüntüsünden okunur.
fn outcome(changes: &[Change], target: &Snapshot, undo: bool) -> Vec<Edit> {
    let fill = |changes: &[Change], mut shift: Shift, out: &mut [MaybeUninit<Edit>]| {
        let mut reader: Option<Reader<_>> = None;
        for (c, slot) in changes.iter().zip(out) {
            let (old, new) = (c.start..c.end, shift.after(c));
            let (range, text) = if undo { (new, old) } else { (old, new) };
            let reader = reader.get_or_insert_with(|| Reader::new(target, chunks_from, text.start));
            slot.write(Edit {
                range,
                insert: reader.read(text),
            });
        }
    };
    let n = changes.len();
    let mut edits = Vec::with_capacity(n);
    let out = &mut edits.spare_capacity_mut()[..n];
    let part = n.div_ceil(tree::threads()).max(tree::PAR_MIN);
    std::thread::scope(|s| {
        let mut shift = Shift::default();
        let mut jobs = changes.chunks(part).zip(out.chunks_mut(part)).peekable();
        while let Some((c, o)) = jobs.next() {
            let from = shift;
            // Son bölüm bu iş parçacığında yapılır.
            if jobs.peek().is_none() {
                fill(c, from, o);
            } else {
                for c in c {
                    shift.after(c);
                }
                s.spawn(move || fill(c, from, o));
            }
        }
    });
    // GÜVENLİK: bölümler `n` yuvanın tamamını kaplar ve `fill` her birini yazar; bir iş
    // parçacığı paniklerse `scope` buraya gelmeden panikler.
    unsafe { edits.set_len(n) };
    edits
}

/// Önceki değişikliklerin toplam kayması.
#[derive(Clone, Copy, Default)]
struct Shift {
    inserted: usize,
    removed: usize,
}

impl Shift {
    /// Eklenen metnin sonraki görüntüdeki aralığı. Değişiklikler sırayla verilmelidir.
    fn after(&mut self, c: &Change) -> Range<usize> {
        let start = c.start + self.inserted - self.removed;
        self.inserted += c.inserted;
        self.removed += c.end - c.start;
        start..start + c.inserted
    }
}

/// Art arda adımların değişikliklerini ilk belgenin koordinatlarında birleştirir. İkişer ikişer
/// birleşir; adım sayısı çok olsa da toplam iş `n log n` kalır.
fn join_all(mut steps: Vec<Vec<Change>>) -> Vec<Change> {
    while steps.len() > 1 {
        let mut it = steps.into_iter();
        let mut next = vec![];
        while let Some(a) = it.next() {
            next.push(match it.next() {
                Some(b) => join(&a, &b),
                None => a,
            });
        }
        steps = next;
    }
    steps.pop().unwrap_or_default()
}

/// `a`, sonra onun sonucuna `b`. Dokunan veya örtüşen değişiklikler tek değişiklik olur.
fn join(a: &[Change], b: &[Change]) -> Vec<Change> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    // `a`nın işlenen bölümünün kayması: ara belge = ilk belge + eklenen - silinen.
    let (mut added, mut removed) = (0, 0);
    while i < a.len() || j < b.len() {
        let mid = a.get(i).map(|c| c.start + added - removed);
        let lo = mid
            .into_iter()
            .chain(b.get(j).map(|c| c.start))
            .min()
            .unwrap_or(0);
        let start = lo + removed - added;
        let mut hi = lo;
        let (mut plus, mut minus) = (0, 0);
        loop {
            if let Some(c) = a.get(i).filter(|c| c.start + added - removed <= hi) {
                hi = hi.max(c.start + added - removed + c.inserted);
                added += c.inserted;
                removed += c.end - c.start;
                i += 1;
            } else if let Some(c) = b.get(j).filter(|c| c.start <= hi) {
                hi = hi.max(c.end);
                plus += c.inserted;
                minus += c.end - c.start;
                j += 1;
            } else {
                break;
            }
        }
        out.push(Change {
            start,
            end: hi + removed - added,
            inserted: hi - lo + plus - minus,
        });
    }
    out
}

/// Her düzenleme önceki adımdaki karşılığının devamıysa hepsini değişikliklere katar ve yeni
/// türü verir; biri bile değilse hiçbir şeye dokunmaz. Doğrusal zamanlıdır.
fn merge(changes: &mut [Change], old: Kind, edits: &[Edit], new: Kind) -> Option<Kind> {
    if changes.len() != edits.len() {
        return None;
    }
    // Her değişikliğin güncel belgedeki yeri, öncekilerin kaymasıyla bulunur.
    let mut shift = Shift::default();
    let mut pairs = changes.iter().map(|c| shift.after(c)).zip(edits);
    match (old, new) {
        (Kind::Typing, Kind::Typing) => {
            if !pairs.all(|(at, e)| e.range == (at.end..at.end)) {
                return None;
            }
            for (c, e) in changes.iter_mut().zip(edits) {
                c.inserted += e.insert.len();
            }
            Some(old)
        }
        (Kind::Delete(dir), Kind::Delete(_)) => {
            // Silmede eklenen metin yoktur: `at` boş aralıktır. Yön tüm imleçlerde aynı olmalı.
            let mut now = dir;
            for (at, e) in pairs {
                let d = if e.range.end == at.start {
                    Direction::Backspace
                } else if e.range.start == at.start {
                    Direction::Forward
                } else {
                    return None;
                };
                if *now.get_or_insert(d) != d {
                    return None;
                }
            }
            for (c, e) in changes.iter_mut().zip(edits) {
                match now {
                    Some(Direction::Backspace) => c.start -= e.range.len(),
                    _ => c.end += e.range.len(),
                }
            }
            Some(Kind::Delete(now))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_undo_redo() {
        let mut b = Buffer::from_bytes(b"a\r\nb\nc".to_vec());
        assert_eq!(b.snapshot().line_range(0), Some(0..1));
        let edits = [
            Edit {
                range: 0..1,
                insert: b"xyz".to_vec(),
            },
            Edit {
                range: 3..4,
                insert: vec![],
            },
        ];
        b.edit(&edits, &[], &[], false).unwrap();
        assert_eq!(b.snapshot().read(0..99), b"xyz\r\n\nc");
        assert!(b.is_dirty());
        let u = b.undo().unwrap();
        assert_eq!(
            u.edits[1],
            Edit {
                range: 5..5,
                insert: b"b".to_vec()
            }
        );
        assert_eq!(b.snapshot().read(0..99), b"a\r\nb\nc");
        assert!(!b.is_dirty());
        b.redo().unwrap();
        assert_eq!(b.snapshot().line_count(), 3);
    }
}
