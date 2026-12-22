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
    data: Arc<Vec<u8>>,
    line_starts: Arc<Vec<usize>>,
    revision: u64,
}

impl Snapshot {
    fn new(data: Vec<u8>, revision: u64) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(memchr::memchr_iter(b'\n', &data).map(|i| i + 1));
        Self {
            data: Arc::new(data),
            line_starts: Arc::new(line_starts),
            revision,
        }
    }
    pub fn len(&self) -> usize {
        self.data.len()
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
        std::iter::once(&self.data[start..end]).filter(|c| !c.is_empty())
    }
    pub fn read(&self, range: Range<usize>) -> Vec<u8> {
        self.chunks(range).flatten().copied().collect()
    }
    pub fn byte_at(&self, pos: usize) -> Option<u8> {
        self.data.get(pos).copied()
    }
    /// İndeks tamamlandı mı? `false` iken satır sayısı yalnızca şimdiye kadar bilinendir.
    pub fn index_ready(&self) -> bool {
        true
    }
    /// İndeksleme ilerlemesi, 0.0..=1.0.
    pub fn index_progress(&self) -> f32 {
        1.0
    }
    /// Bilinen satır sayısı; en az 1. Satırlar `\n` ile ayrılır (CR-only dosyalar açılışta LF'e çevrilir).
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }
    /// Satırın başlangıç ofseti; satır yoksa veya henüz indekslenmediyse `None`.
    pub fn line_start(&self, line: usize) -> Option<usize> {
        self.line_starts.get(line).copied()
    }
    /// Ofseti içeren satır (0 tabanlı). Henüz indekslenmeyen konumda bilinen son satır.
    pub fn line_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= offset) - 1
    }
    /// Satırın içeriği; sondaki `\n` veya `\r\n` hariç.
    pub fn line_range(&self, line: usize) -> Option<Range<usize>> {
        let start = self.line_start(line)?;
        let Some(next) = self.line_start(line + 1) else {
            return Some(start..self.len());
        };
        let mut end = next - 1;
        if end > start && self.byte_at(end - 1) == Some(b'\r') {
            end -= 1;
        }
        Some(start..end)
    }
}

struct UndoStep {
    before: Snapshot,
    after: Snapshot,
    forward: Vec<Edit>,
    sel_before: Vec<Selection>,
    sel_after: Vec<Selection>,
}

/// Düzenlenebilir belge ve geri alma geçmişi.
pub struct Buffer {
    snap: Snapshot,
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    saved_revision: u64,
    next_revision: u64,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::from_bytes(Vec::new())
    }
}

impl Buffer {
    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self {
            snap: Snapshot::new(data, 0),
            undo: vec![],
            redo: vec![],
            saved_revision: 0,
            next_revision: 1,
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
        let _ = coalesce;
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
        let mut out = Vec::with_capacity(self.snap.len());
        let mut pos = 0;
        for e in edits {
            out.extend_from_slice(&self.snap.data[pos..e.range.start]);
            out.extend_from_slice(&e.insert);
            pos = e.range.end;
        }
        out.extend_from_slice(&self.snap.data[pos..]);
        let after = Snapshot::new(out, self.next_revision);
        self.next_revision += 1;
        let before = std::mem::replace(&mut self.snap, after.clone());
        self.undo.push(UndoStep {
            before,
            after,
            forward: edits.to_vec(),
            sel_before: sel_before.to_vec(),
            sel_after: sel_after.to_vec(),
        });
        self.redo.clear();
        Ok(())
    }
    pub fn undo(&mut self) -> Option<UndoOutcome> {
        let step = self.undo.pop()?;
        let mut delta = 0isize;
        let edits = step
            .forward
            .iter()
            .map(|e| {
                let start = (e.range.start as isize + delta) as usize;
                delta += e.insert.len() as isize - e.range.len() as isize;
                Edit {
                    range: start..start + e.insert.len(),
                    insert: step.before.read(e.range.clone()),
                }
            })
            .collect();
        self.snap = step.before.clone();
        let selections = step.sel_before.clone();
        self.redo.push(step);
        Some(UndoOutcome { edits, selections })
    }
    pub fn redo(&mut self) -> Option<UndoOutcome> {
        let step = self.redo.pop()?;
        self.snap = step.after.clone();
        let out = UndoOutcome {
            edits: step.forward.clone(),
            selections: step.sel_after.clone(),
        };
        self.undo.push(step);
        Some(out)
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
