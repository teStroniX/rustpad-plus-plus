//! Çok sayıda değiştirmenin sınırlı bloklarda toplanması.
use crate::scan::Source;
use rp_text::Edit;
use std::ops::Range;

/// Bu sayıya kadar her eşleşme ayrı düzenlemedir.
pub(crate) const MAX_EDITS: usize = 20_000;
/// Aradaki el değmemiş metin bundan uzunsa bloklar birleşmez; kopyalanan metin böyle sınırlanır.
pub(crate) const MERGE_GAP: usize = 256;
pub(crate) const MERGE_SIZE: usize = 1 << 20;

/// Sıralı düzenlemeleri alır; sayı eşiği aşınca yakın olanları tek düzenlemede toplar.
pub(crate) struct Merger<'a, S> {
    src: &'a S,
    max: usize,
    merging: bool,
    edits: Vec<Edit>,
    /// Son bloktaki aradaki metni sırayla okur; ilk birleşmede açılır.
    reader: Option<Reader<'a>>,
}

impl<'a, S: Source> Merger<'a, S> {
    pub fn new(src: &'a S, max: usize) -> Self {
        Self {
            src,
            max,
            merging: false,
            edits: vec![],
            reader: None,
        }
    }

    pub fn push(&mut self, range: Range<usize>, insert: &[u8]) {
        if !self.merging && self.edits.len() == self.max {
            self.merging = true;
            for e in std::mem::take(&mut self.edits) {
                self.merge(e.range, &e.insert);
            }
        }
        if self.merging {
            self.merge(range, insert);
        } else {
            self.edits.push(Edit {
                range,
                insert: insert.to_vec(),
            });
        }
    }

    fn merge(&mut self, range: Range<usize>, insert: &[u8]) {
        let src = self.src;
        match self.edits.last_mut() {
            Some(p) if range.start - p.range.end <= MERGE_GAP && p.insert.len() < MERGE_SIZE => {
                let from = p.range.end;
                let reader = self.reader.get_or_insert_with(|| Reader {
                    chunks: Box::new(src.chunks(from..src.len())),
                    rest: &[],
                });
                reader.take(range.start - from, |c| p.insert.extend_from_slice(c));
                reader.take(range.len(), |_| {});
                p.insert.extend_from_slice(insert);
                p.range.end = range.end;
            }
            last => {
                if let Some(p) = last {
                    p.insert.shrink_to_fit();
                }
                self.reader = None;
                self.edits.push(Edit {
                    range,
                    insert: insert.to_vec(),
                });
            }
        }
    }

    pub fn finish(self) -> Vec<Edit> {
        self.edits
    }
}

struct Reader<'a> {
    chunks: Box<dyn Iterator<Item = &'a [u8]> + 'a>,
    rest: &'a [u8],
}

impl Reader<'_> {
    fn take(&mut self, mut n: usize, mut f: impl FnMut(&[u8])) {
        while n > 0 {
            if self.rest.is_empty() {
                match self.chunks.next() {
                    Some(c) => self.rest = c,
                    None => return,
                }
            }
            let (head, tail) = self.rest.split_at(n.min(self.rest.len()));
            f(head);
            n -= head.len();
            self.rest = tail;
        }
    }
}
