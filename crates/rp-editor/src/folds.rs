//! Kod katlama. Bloklar girintiden bulunur; kapanış satırı görünür kalır.
use crate::guides::indent;
use crate::mapping::{Change, Mapper};
use crate::rows::{Hidden, RowMap};
use crate::state::Reveal;
use crate::{EditorView, nav};
use rp_text::{Selection, Snapshot};
use std::ops::Range;
use std::sync::Arc;

/// Bir bloğun sonu en fazla bu kadar satır aranır; "tümünü katla" da bu kadarına bakar.
const MAX_LINES: usize = 2_000_000;
/// Başlığın altındaki ilk dolu satır bu kadar boş satır içinde aranır.
const NEAR: usize = 50;

/// Kapalı bloklar. Her aralık başlık satırının sonundan gizlenen son satırın sonuna kadardır;
/// bayt tutulduğu için düzenlemede satırıyla birlikte kayar.
#[derive(Clone, Debug, Default)]
pub struct Folds {
    list: Vec<Range<usize>>,
    /// Her değişiklikte artar.
    pub version: u64,
}

/// Satır bir bloğu açıyor mu: altındaki ilk dolu satır daha içeride mi?
pub fn opens(s: &Snapshot, line: usize, tab: usize) -> bool {
    let Some(own) = indent(s, line, tab) else {
        return false;
    };
    (line + 1..nav::known_lines(s))
        .take(NEAR)
        .find_map(|l| indent(s, l, tab))
        .is_some_and(|below| below > own)
}

/// Bloğun gizlenecek satırları; sondaki boş satırlar dışarıda kalır.
fn body(s: &Snapshot, line: usize, tab: usize) -> Option<Range<usize>> {
    if !opens(s, line, tab) {
        return None;
    }
    let own = indent(s, line, tab)?;
    let (known, mut last) = (nav::known_lines(s), line);
    for l in line + 1..known {
        if l - line > MAX_LINES {
            return None;
        }
        match indent(s, l, tab) {
            Some(c) if c <= own => break,
            Some(_) => last = l,
            None => {}
        }
    }
    Some(line + 1..last + 1)
}

/// Belgedeki bütün bloklar: (başlık, son satır), başlığa göre sıralı.
fn all(s: &Snapshot, tab: usize) -> Vec<(usize, usize)> {
    let known = nav::known_lines(s);
    let mut out = vec![];
    // Açık bloklar: başlık ve girintisi.
    let mut open: Vec<(usize, usize)> = vec![];
    let mut last = 0;
    for l in 0..known.min(MAX_LINES) {
        let Some(c) = indent(s, l, tab) else { continue };
        while let Some(&(line, _)) = open.last().filter(|o| o.1 >= c) {
            open.pop();
            if last > line {
                out.push((line, last));
            }
        }
        open.push((l, c));
        last = l;
    }
    if known <= MAX_LINES {
        out.extend(open.into_iter().filter(|o| last > o.0).map(|o| (o.0, last)));
    }
    out.sort_unstable();
    out
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    fn find(&self, header: &Range<usize>) -> Option<usize> {
        let i = self.list.partition_point(|f| f.start < header.start);
        self.list.get(i).filter(|f| f.start <= header.end).map(|_| i)
    }
    fn add(&mut self, s: &Snapshot, lines: &Range<usize>) {
        let start = nav::line_range(s, lines.start - 1).end;
        let end = nav::line_range(s, lines.end - 1).end;
        let i = self.list.partition_point(|f| f.start < start);
        self.list.insert(i, start..end);
        self.version += 1;
    }
    fn set(&mut self, list: Vec<Range<usize>>) {
        self.list = list;
        self.version += 1;
    }
    pub fn shift<E: Change>(&mut self, m: &Mapper<E>) {
        if self.list.is_empty() {
            return;
        }
        for f in &mut self.list {
            let start = m.map(f.start, false);
            *f = start..m.map(f.end, false).max(start);
        }
        self.list.retain(|f| !f.is_empty());
        self.list.dedup_by_key(|f| f.start);
        self.version += 1;
    }
    /// Başka bir programın yenilediği belgede artık blok açmayan başlıkları bırakır.
    fn validate(&mut self, s: &Snapshot, tab: usize) {
        let n = self.list.len();
        self.list
            .retain(|f| f.end <= s.len() && opens(s, s.line_of(f.start), tab));
        self.version += (n != self.list.len()) as u64;
    }
    /// Gizlenen satırlar.
    fn hidden(&self, s: &Snapshot) -> Hidden {
        let mut h = Hidden::default();
        for f in &self.list {
            h.push(s.line_of(f.start) + 1..s.line_of(f.end) + 1);
        }
        h
    }
}

/// Gizli satırların hesaplandığı durum: (sürüm, katlama sürümü).
pub type HiddenKey = (u64, u64);

impl EditorView {
    /// Yalnızca verilen satırları gösterir; `None` ile bütün belgeye döner. Süzme açıkken katlama
    /// uygulanmaz.
    pub fn set_filter(&mut self, f: Option<Arc<Hidden>>) {
        if self.filter.is_some() && f.is_none() {
            self.state.reveal = Some(Reveal::Center);
        }
        self.filter = f.filter(|h| !h.is_empty());
        self.caches.hidden_key = None;
    }
    /// `set_filter` gibi, ama aynı süzgeç yeniden verilirse bir şey yapmaz. Değiştiyse `true`.
    pub fn set_filter_if_changed(&mut self, f: Option<Arc<Hidden>>) -> bool {
        let same = match (&self.filter, &f) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || b.is_empty(),
            (None, Some(b)) => b.is_empty(),
            (a, None) => a.is_none(),
        };
        if !same {
            self.set_filter(f);
        }
        !same
    }
    pub fn is_filtered(&self) -> bool {
        self.filter.is_some()
    }

    /// Gizli satırları son duruma getirir. Karşılaştırmada iki taraf hizalı kalsın diye hiçbir
    /// satır gizlenmez.
    pub(crate) fn refresh_hidden(&mut self, s: &Snapshot) {
        if self.diff.is_some() {
            self.caches.hidden = None;
            self.caches.hidden_key = None;
            return;
        }
        if self.filter.is_some() {
            self.caches.hidden.clone_from(&self.filter);
            return;
        }
        let key = (s.revision(), self.folds.version);
        if self.caches.hidden_key != Some(key) {
            let h = (!self.folds.is_empty()).then(|| self.folds.hidden(s));
            self.caches.hidden = h.filter(|h| !h.is_empty()).map(Arc::new);
            self.caches.hidden_key = Some(key);
        }
    }

    pub(crate) fn row_map(&self) -> RowMap {
        RowMap {
            diff: self.aligned(),
            hidden: self.caches.hidden.clone(),
        }
    }

    pub(crate) fn validate_folds(&mut self, s: &Snapshot) {
        if !self.folds.is_empty() {
            self.folds.validate(s, self.state.tab);
        }
    }

    /// Gizli satıra düşen konumu hareket yönündeki görünür satıra taşır.
    pub(crate) fn skip_hidden(&self, s: &Snapshot, pos: usize, forward: bool) -> usize {
        let Some(h) = &self.caches.hidden else { return pos };
        let Some(r) = h.around(s.line_of(pos)) else {
            return pos;
        };
        let below = (r.end < nav::known_lines(s)).then(|| nav::line_range(s, r.end).start);
        let above = r.start.checked_sub(1).map(|l| nav::line_range(s, l).end);
        let (first, second) = if forward { (below, above) } else { (above, below) };
        first.or(second).unwrap_or(pos)
    }

    /// Bir imleç katlanan bloğun içine gittiyse (arama, satıra gitme, geri alma) bloğu açar.
    pub(crate) fn unfold_carets(&mut self, s: &Snapshot) {
        if self.filter.is_some() || self.folds.is_empty() {
            return;
        }
        let lines: Vec<_> = {
            let Some(h) = &self.caches.hidden else { return };
            let heads = self.selections.iter().map(|x| s.line_of(x.head));
            heads.filter(|l| h.around(*l).is_some()).collect()
        };
        if lines.is_empty() {
            return;
        }
        self.folds.list.retain(|f| {
            let (header, last) = (s.line_of(f.start), s.line_of(f.end));
            !lines.iter().any(|l| header < *l && *l <= last)
        });
        self.folds.version += 1;
        self.refresh_hidden(s);
    }

    /// Kapalı bloğun başlığı mı?
    pub(crate) fn is_folded(&self, header: &Range<usize>) -> bool {
        self.filter.is_none() && self.folds.find(header).is_some()
    }

    /// Satırdaki bloğu açar ya da kapatır; satır blok açmıyorsa `false`.
    pub(crate) fn toggle_fold(&mut self, s: &Snapshot, line: usize) -> bool {
        match self.folds.find(&nav::line_range(s, line)) {
            Some(i) => {
                self.folds.list.remove(i);
                self.folds.version += 1;
            }
            None => {
                let Some(lines) = body(s, line, self.state.tab) else {
                    return false;
                };
                self.folds.add(s, &lines);
                self.leave_hidden(s);
            }
        }
        self.refresh_hidden(s);
        true
    }

    /// İmlecin satırındaki bloğu açar ya da kapatır. Satır blok açmıyorsa onu saran blok kapanır.
    pub(crate) fn toggle_here(&mut self, s: &Snapshot) {
        let line = s.line_of(self.primary().head);
        if self.toggle_fold(s, line) {
            return;
        }
        // Boş satır üstündeki dolu satırın bloğundadır.
        let mut depth = indent(s, line, self.state.tab);
        for l in (0..line).rev().take(MAX_LINES) {
            let Some(c) = indent(s, l, self.state.tab) else {
                continue;
            };
            if depth.is_none_or(|d| c < d) {
                if self.toggle_fold(s, l) {
                    return;
                }
                depth = Some(c);
            }
        }
    }

    pub(crate) fn fold_all(&mut self, s: &Snapshot) {
        let end = |l: usize| nav::line_range(s, l).end;
        let list = all(s, self.state.tab).into_iter().map(|(a, b)| end(a)..end(b));
        self.folds.set(list.collect());
        self.leave_hidden(s);
        self.refresh_hidden(s);
        self.state.reveal = Some(Reveal::Nearest);
    }

    pub(crate) fn unfold_all(&mut self, s: &Snapshot) {
        self.folds.set(vec![]);
        self.refresh_hidden(s);
        self.state.reveal = Some(Reveal::Nearest);
    }

    /// Kapanan blokta kalan imleçler başlığın sonuna çıkar.
    fn leave_hidden(&mut self, s: &Snapshot) {
        self.refresh_hidden(s);
        let fix = |p: usize| self.skip_hidden(s, p, false);
        let sels: Vec<_> = self
            .selections
            .iter()
            .map(|x| {
                let head = fix(x.head);
                if head == x.head {
                    *x
                } else {
                    Selection::caret(head)
                }
            })
            .collect();
        if sels != self.selections {
            self.place(sels, vec![], self.primary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    const CODE: &str = "f {\n    if x {\n        a\n\n        b\n    }\n    c\n}\n\nz\n";

    fn snap(t: &str) -> Snapshot {
        Buffer::from_bytes(t.into()).snapshot()
    }

    #[test]
    fn blocks_end_before_the_closing_line() {
        let s = snap(CODE);
        assert_eq!(body(&s, 0, 4), Some(1..7));
        assert_eq!(body(&s, 1, 4), Some(2..5));
        assert_eq!([2, 5, 8, 9].map(|l| body(&s, l, 4)), [None, None, None, None]);
        assert_eq!(all(&s, 4), [(0, 6), (1, 4)]);
        // Son blok kapanmadan belge biterse sondaki boş satırlar dışarıda kalır.
        assert_eq!(all(&snap("a:\n  b\n  c\n\n"), 4), [(0, 2)]);
    }

    #[test]
    fn all_agrees_with_single_blocks() {
        let s = snap("a\n  b\n    c\n  d\n e\nf\n\n\n   g\nh\n");
        let one: Vec<_> = (0..nav::known_lines(&s))
            .filter_map(|l| Some((l, body(&s, l, 4)?.end - 1)))
            .collect();
        assert_eq!(all(&s, 4), one);
    }
}
