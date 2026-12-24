//! İki belgeyi yan yana karşılaştırma.
pub mod transfer;

use crate::app::App;
use crate::documents::{DocId, DocKey};
use crate::files::DialogRequest;
use crate::i18n::T;
use crate::jobs::Msg;
use crate::pick::{Item, Pick, PickAction, PickKind};
use eframe::Frame;
use rp_diff::{Comparison, Hunk, Inner, Options};
use rp_editor::{DiffKind, DiffLayer};
use rp_text::{Eol, Selection, Snapshot};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Bundan büyük belgelerde yazma durunca yeniden karşılaştırılır.
const LARGE: usize = 4 << 20;
const LARGE_WAIT: Duration = Duration::from_millis(400);

/// Karşılaştırılan iki içerik ve seçenekler.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wanted {
    keys: [DocKey; 2],
    options: Options,
}

pub struct Shown {
    of: Wanted,
    hunks: Vec<Hunk>,
    parts: Vec<Hunk>,
    inner: [Vec<Inner>; 2],
    pub layers: [Arc<DiffLayer>; 2],
    /// Katmanların uyduğu satır sayıları.
    lines: [usize; 2],
    eol_differs: bool,
}

pub struct Compare {
    id: u64,
    /// Sol ve sağ bölmedeki belgeler.
    docs: [DocId; 2],
    /// Bölme karşılaştırma için açıldı; bitince birleştirilir.
    split: bool,
    pub shown: Option<Shown>,
    running: bool,
    /// Büyük belgede en son görülen içerik ve ne zaman değiştiği.
    changed: Option<(Wanted, Instant)>,
    /// İki görünümün ortak kaydırma konumu.
    pub scroll: Option<(f64, f64)>,
    /// Belgeler yüklendiğindeki içerik ve seçim; ilk sonuçta kullanıcı kıpırdamadıysa ilk farka gidilir.
    began: Option<Place>,
    /// Son gidilen fark ve imlecin konduğu yer; aynı satıra düşen iki fark böyle ayrılır.
    at: Option<(usize, usize, usize)>,
    /// İlk sonuçta ilk fark yerine gidilecek satır; odaktaki bölmede.
    pub line: Option<usize>,
}

type Place = ([DocKey; 2], usize, Selection);

/// Çubukta gösterilecek durum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Working,
    Same,
    /// Yalnızca satır sonu türü farklı.
    OnlyEol,
    /// İmlecin üstünde olduğu fark (0 tabanlı) ve toplam.
    Differs(Option<usize>, usize),
}

fn side(h: &Hunk, i: usize) -> &Range<usize> {
    if i == 0 { &h.left } else { &h.right }
}

fn layers(parts: &[Hunk], inner: &[Vec<Inner>; 2]) -> [DiffLayer; 2] {
    let mut l = [DiffLayer::default(), DiffLayer::default()];
    for h in parts {
        let common = h.left.len().min(h.right.len());
        for (i, only) in [DiffKind::Removed, DiffKind::Added].into_iter().enumerate() {
            let (r, other) = (side(h, i), side(h, 1 - i));
            l[i].mark(r.start..r.start + common, DiffKind::Changed);
            l[i].mark(r.start + common..r.end, only);
            l[i].gap(r.end, other.len() - common);
        }
    }
    for (l, inner) in l.iter_mut().zip(inner) {
        l.set_inner(inner.clone());
    }
    l
}

impl App {
    /// Karşılaştırma açıksa kapatır. Yan yana iki farklı belge varsa onları, yoksa seçileni karşılaştırır.
    pub fn toggle_compare(&mut self, frame: &Frame) {
        if self.is_comparing() {
            return self.end_compare();
        }
        let Some(id) = self.ws.active_id() else { return };
        if let [a, b] = &self.ws.panes[..]
            && let (Some(a), Some(b)) = (a.tabs.get(a.active), b.tabs.get(b.active))
            && a.doc != b.doc
        {
            return self.start_compare(a.doc, b.doc);
        }
        // Dokunulmamış boş sekme, dosya açılınca yerini ona bırakır.
        if self.ws.active_doc().is_some_and(|d| d.is_pristine()) {
            return self.toasts.info(self.t(T::CompareEmpty));
        }
        let ids = self.ws.panes.iter().flat_map(|p| p.tabs.iter().map(|t| t.doc));
        let mut others: Vec<DocId> = vec![];
        for o in ids {
            if o != id && !others.contains(&o) {
                others.push(o);
            }
        }
        if others.is_empty() {
            return self.pick_compare_file(id, frame);
        }
        let mut items: Vec<_> = others
            .iter()
            .filter_map(|o| self.ws.docs.get(o))
            .map(|d| {
                let dir = d.path.as_deref().and_then(|p| p.parent());
                let detail = dir.map(|p| p.to_string_lossy().into_owned());
                Item::new(self.doc_name(d), PickAction::Compare(d.id)).detail(detail.unwrap_or_default())
            })
            .collect();
        items.push(Item::new(
            self.t(T::CompareFile).to_owned(),
            PickAction::CompareFile,
        ));
        self.pick = Some(Pick::from_items(PickKind::Compare, items));
    }

    pub fn pick_compare_file(&mut self, doc: DocId, frame: &Frame) {
        let dir = crate::app::parent_dir(self.active_path().as_deref());
        self.dialog(DialogRequest::Compare { doc, dir }, frame);
    }

    pub fn compare_with_file(&mut self, doc: DocId, path: std::path::PathBuf) {
        self.open_path(path, None);
        match self.ws.active_id() {
            Some(other) if other != doc => self.start_compare(doc, other),
            _ => self.toasts.info(self.t(T::CompareSelf)),
        }
    }

    pub fn start_compare(&mut self, left: DocId, right: DocId) {
        if left == right || !self.ws.docs.contains_key(&left) || !self.ws.docs.contains_key(&right) {
            return;
        }
        self.end_compare_keeping(&[left, right]);
        let split = self.ws.panes.len() == 1;
        self.ws.show_pair(left, right);
        self.next_compare += 1;
        self.compare = Some(Compare {
            id: self.next_compare,
            docs: [left, right],
            split,
            shown: None,
            running: false,
            changed: None,
            scroll: None,
            began: None,
            at: None,
            line: None,
        });
        self.show_active();
    }

    pub fn end_compare(&mut self) {
        self.end_compare_keeping(&[]);
    }

    fn end_compare_keeping(&mut self, keep: &[DocId]) {
        // Gizliyken bölmeler artık kullanıcının başka işi içindir.
        let shown = self.is_comparing();
        let Some(c) = self.compare.take() else { return };
        for t in self.ws.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            t.view.set_diff(None);
        }
        // Son commit'teki hal yalnızca karşılaştırma için açılmıştı.
        for id in c.docs {
            if !keep.contains(&id) && self.ws.docs.get(&id).is_some_and(|d| d.base_of.is_some()) {
                self.ws.remove_doc(id);
            }
        }
        if c.split && shown && self.ws.panes.len() > 1 {
            self.ws.toggle_split();
        }
        self.show_active();
    }

    /// `from` kapatılıyor: aynı dosya `to` olarak zaten açık. Karşılaştırma onunla sürer.
    pub fn compare_twin(&mut self, docs: [DocId; 2], from: DocId, to: DocId) {
        let [a, b] = docs.map(|d| if d == from { to } else { d });
        if a == b {
            self.end_compare();
            self.toasts.info(self.t(T::CompareSelf));
        } else {
            self.start_compare(a, b);
        }
    }

    pub fn compared_docs(&self) -> Option<[DocId; 2]> {
        self.compare.as_ref().map(|c| c.docs)
    }

    fn compare_place(&self) -> Option<Place> {
        let selection = self.ws.active_tab()?.view.primary();
        Some((self.compare_wanted()?.keys, self.ws.focused, selection))
    }

    /// Karşılaştırılan iki belge şu anda yan yana görünüyor mu?
    pub fn is_comparing(&self) -> bool {
        let Some(c) = &self.compare else { return false };
        let shown = |i: usize| {
            let p = self.ws.panes.get(i)?;
            Some(p.tabs.get(p.active)?.doc)
        };
        self.ws.panes.len() == 2 && [shown(0), shown(1)] == c.docs.map(Some)
    }

    /// Bölmedeki görünümün fark katmanı.
    pub fn compare_layer(&self, pane: usize) -> Option<Arc<DiffLayer>> {
        let shown = self.compare.as_ref()?.shown.as_ref()?;
        self.is_comparing().then(|| shown.layers[pane].clone())
    }

    #[cfg(test)]
    pub fn compare_is_current(&self) -> bool {
        let shown = self.compare.as_ref().and_then(|c| c.shown.as_ref());
        shown.is_some_and(|s| Some(s.of) == self.compare_wanted())
    }

    fn compare_wanted(&self) -> Option<Wanted> {
        let [a, b] = self.compare.as_ref()?.docs.map(|d| self.ws.docs.get(&d));
        Some(Wanted {
            keys: [a?.key(), b?.key()],
            options: Options {
                ignore_space: self.compare_ignore_space,
            },
        })
    }

    /// Belgeler değiştiyse arka planda yeniden karşılaştırır.
    pub fn refresh_compare(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.compare else { return };
        // Belge kapandıysa veya bölmeler birleştiyse karşılaştırma biter.
        if self.ws.panes.len() < 2 || c.docs.iter().any(|d| !self.ws.docs.contains_key(d)) {
            return self.end_compare();
        }
        let docs = c.docs.map(|d| &self.ws.docs[&d]);
        let texts = docs.map(|d| d.buffer.snapshot());
        if !self.is_comparing() || docs.iter().any(|d| d.loading) {
            return;
        }
        if c.began.is_none() {
            let place = self.compare_place();
            if let Some(c) = &mut self.compare {
                c.began = place;
            }
        }
        if texts.iter().any(|s| !s.index_ready()) {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        let Some(want) = self.compare_wanted() else { return };
        self.follow_edits(&texts);
        let Some(c) = &mut self.compare else { return };
        if c.running || c.shown.as_ref().is_some_and(|s| s.of == want) {
            return;
        }
        if c.shown.is_some() && texts.iter().map(Snapshot::len).sum::<usize>() > LARGE {
            let since = match c.changed {
                Some((w, t)) if w == want => t,
                _ => c.changed.insert((want, Instant::now())).1,
            };
            if let Some(left) = LARGE_WAIT.checked_sub(since.elapsed()).filter(|l| !l.is_zero()) {
                ctx.request_repaint_after(left);
                return;
            }
        }
        c.running = true;
        let id = c.id;
        self.jobs.spawn(
            move |_| Msg::Compared {
                id,
                result: Some(Box::new((
                    want.keys,
                    rp_diff::compare(&texts[0], &texts[1], want.options),
                ))),
                options: want.options,
            },
            move || Msg::Compared {
                id,
                result: None,
                options: want.options,
            },
        );
    }

    /// Yeni sonuç gelene dek renkler, eklenen veya silinen satırlarla birlikte kayar.
    fn follow_edits(&mut self, texts: &[Snapshot; 2]) {
        let Some(shown) = self.compare.as_mut().and_then(|c| c.shown.as_mut()) else {
            return;
        };
        for (i, s) in texts.iter().enumerate() {
            let delta = s.line_count() as isize - shown.lines[i] as isize;
            if delta == 0 {
                continue;
            }
            let p = &self.ws.panes[i];
            let caret = s.line_of(p.tabs[p.active].view.primary().head);
            let mut layer = DiffLayer::clone(&shown.layers[i]);
            layer.shift(caret.saturating_sub(delta.max(0) as usize), delta);
            shown.layers[i] = Arc::new(layer);
            shown.lines[i] = s.line_count();
        }
    }

    pub fn on_compared(&mut self, id: u64, options: Options, result: Option<Box<([DocKey; 2], Comparison)>>) {
        let Some(c) = self.compare.as_mut().filter(|c| c.id == id) else {
            return;
        };
        c.running = false;
        let Some(r) = result else {
            let text = crate::i18n::fill(self.t(T::OperationFailed), &[self.t(T::InternalError)]);
            self.toasts.error(text);
            return self.end_compare();
        };
        let (keys, comparison) = *r;
        let of = Wanted { keys, options };
        // Bu arada değişen belge için hemen yenisi başlar.
        if self.compare_wanted() != Some(of) {
            return;
        }
        let Some(c) = &mut self.compare else { return };
        let lines = c.docs.map(|d| self.ws.docs[&d].buffer.snapshot().line_count());
        let first = c.shown.is_none();
        c.shown = Some(Shown {
            of,
            layers: layers(&comparison.parts, &comparison.inner).map(Arc::new),
            hunks: comparison.hunks,
            parts: comparison.parts,
            inner: comparison.inner,
            lines,
            eol_differs: comparison.eol_differs,
        });
        c.scroll = None;
        c.at = None;
        let began = c.began;
        let still = began == self.compare_place();
        if first && still && self.is_comparing() {
            match self.compare.as_mut().and_then(|c| c.line.take()) {
                Some(line) => {
                    if let Some((tab, d)) = self.ws.active_mut() {
                        tab.view.go_to_line(&d.buffer, line);
                    }
                }
                None => self.go_to_diff_at(0),
            }
        }
    }

    /// Farkın, odaktaki bölmede imlecin konacağı satırı.
    fn diff_line(&self, h: &Hunk) -> usize {
        let last = self
            .ws
            .active_doc()
            .map_or(1, |d| d.buffer.snapshot().line_count())
            - 1;
        side(h, self.ws.focused).start.min(last)
    }

    pub fn caret_line(&self) -> usize {
        let caret = |t: &crate::documents::Tab| t.view.primary().head;
        match (self.ws.active_tab(), self.ws.active_doc()) {
            (Some(t), Some(d)) => d.buffer.snapshot().line_of(caret(t)),
            _ => 0,
        }
    }

    /// Sonraki veya önceki farka gider; uçlarda başa ya da sona döner.
    pub fn go_to_diff(&mut self, forward: bool) {
        let Some(s) = self.compare.as_ref().and_then(|c| c.shown.as_ref()) else {
            return;
        };
        if !self.is_comparing() || s.hunks.is_empty() {
            return;
        }
        let (at, n) = (self.caret_line(), s.hunks.len());
        let i = if let Some(i) = self.diff_at_caret() {
            (if forward { i + 1 } else { i + n - 1 }) % n
        } else if forward {
            let i = s.hunks.partition_point(|h| self.diff_line(h) <= at);
            i % s.hunks.len()
        } else {
            let i = s.hunks.partition_point(|h| self.diff_line(h) < at);
            i.checked_sub(1).unwrap_or(s.hunks.len() - 1)
        };
        self.go_to_diff_at(i);
    }

    fn go_to_diff_at(&mut self, i: usize) {
        let shown = self.compare.as_ref().and_then(|c| c.shown.as_ref());
        let Some(line) = shown.and_then(|s| s.hunks.get(i)).map(|h| self.diff_line(h)) else {
            return;
        };
        if let Some((tab, doc)) = self.ws.active_mut() {
            tab.view.go_to_diff(&doc.buffer, line);
        }
        let pane = self.ws.focused;
        if let Some(c) = &mut self.compare {
            c.at = Some((i, pane, line));
        }
        self.focus_editor = true;
    }

    /// İmleç son gidilen farkın üstünde duruyorsa o fark.
    fn diff_at_caret(&self) -> Option<usize> {
        let (i, pane, line) = self.compare.as_ref()?.at?;
        (pane == self.ws.focused && line == self.caret_line()).then_some(i)
    }

    pub fn compare_status(&self) -> Status {
        let Some(c) = &self.compare else {
            return Status::Working;
        };
        let Some(s) = &c.shown else {
            return Status::Working;
        };
        if s.hunks.is_empty() {
            // CR belgeler bellekte LF tutulur; türleri yalnızca biçimden bilinir.
            let cr = c
                .docs
                .map(|d| self.ws.docs.get(&d).is_some_and(|d| d.format.eol == Eol::Cr));
            let differs = s.eol_differs || (cr[0] != cr[1] && s.lines[0] > 1);
            return if differs && !s.of.options.ignore_space {
                Status::OnlyEol
            } else {
                Status::Same
            };
        }
        let at = self.caret_line();
        let i = s.hunks.partition_point(|h| self.diff_line(h) <= at);
        let current = i.checked_sub(1).filter(|&i| {
            let h = &s.hunks[i];
            at == self.diff_line(h) || side(h, self.ws.focused).contains(&at)
        });
        Status::Differs(self.diff_at_caret().or(current), s.hunks.len())
    }
}
