//! Satır süzme: belgenin yalnızca aranan metni içeren satırları gösterilir.
use crate::app::App;
use crate::documents::{DocId, DocKey, Document};
use crate::jobs::{Jobs, Msg};
use rp_editor::{EditorView, Hidden};
use rp_search::{Cancel, Matcher, Query, SearchError};
use rp_text::Snapshot;
use std::sync::Arc;

/// Biten tarama.
pub struct Filtered {
    id: u64,
    /// `None` ise tarama yarıda kaldı.
    done: Option<Done>,
}

struct Done {
    key: DocKey,
    query: Query,
    /// Eşleşen satırlar, sıralı.
    lines: Arc<Vec<usize>>,
    hidden: Arc<Hidden>,
}

struct Task {
    id: u64,
    key: DocKey,
    query: Query,
    cancel: Cancel,
}

#[derive(Default)]
pub struct LineFilter {
    pub query: Query,
    /// Metin kutusu odağı alsın.
    pub focus: bool,
    pub error: Option<SearchError>,
    result: Option<Done>,
    task: Option<Task>,
    /// Görünüme verilen sonuç günceldir.
    shown: bool,
}

/// Taramalar arasında benzersiz numara.
fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// `old` satırlarının sonuncusundan itibaren tarar; `from` o satırdır.
fn scan(s: &Snapshot, m: &Matcher, old: &[usize], from: usize, c: &Cancel) -> Vec<usize> {
    let mut lines = old[..old.partition_point(|l| *l < from)].to_vec();
    let start = s.line_start(from).unwrap_or(0);
    // Aynı satırdaki öteki eşleşmelerde satır yeniden aranmaz.
    let mut end = 0;
    m.for_each(s, start..s.len(), c, &mut |r| {
        if r.start >= end || lines.is_empty() {
            let line = s.line_of(r.start);
            if lines.last() != Some(&line) {
                lines.push(line);
            }
            end = s.line_start(line + 1).unwrap_or(usize::MAX);
        }
        true
    });
    lines
}

impl LineFilter {
    /// Süzgeç belgenin son haline uygun değilse yeniden tarar, sonucu görünüme verir.
    pub fn refresh(&mut self, jobs: &Jobs, d: &Document, view: &mut EditorView) {
        if d.loading {
            return;
        }
        if self.query.pattern.is_empty() {
            self.cancel();
            self.error = None;
            self.result = None;
            view.set_filter_if_changed(None);
            return;
        }
        let (key, s) = (d.key(), d.buffer.snapshot());
        let same = |k: &DocKey, q: &Query| *k == key && *q == self.query;
        let fresh = self.result.as_ref().is_some_and(|r| same(&r.key, &r.query));
        let running = self.task.as_ref().is_some_and(|t| same(&t.key, &t.query));
        if !fresh && !running && s.index_ready() {
            self.start(jobs, d, &s);
        }
        // Belge kısaldıysa eski satır numaraları yeni sonuç gelene dek kullanılamaz.
        let last = |r: &Done| r.lines.last().copied().unwrap_or(0);
        self.result
            .take_if(|r| r.key.generation != key.generation || last(r) >= s.line_count());
        let hidden = self.result.as_ref().map(|r| r.hidden.clone());
        if view.set_filter_if_changed(hidden) || !self.shown {
            self.shown = true;
            if view.at_end() && d.follow {
                view.scroll_to_end();
            }
        }
    }

    fn start(&mut self, jobs: &Jobs, d: &Document, s: &Snapshot) {
        self.cancel();
        let m = match Matcher::new(&self.query) {
            Ok(m) => m,
            Err(e) => {
                self.error = Some(e);
                self.result = None;
                return;
            }
        };
        self.error = None;
        // Yalnızca sona eklendiyse eski sonuç sürdürülür; önceki son satır uzamış olabilir.
        let grown = self
            .result
            .as_ref()
            .filter(|r| r.query == self.query && d.only_grew(r.key));
        let (old, from) = grown.map_or((Arc::default(), 0), |r| (r.lines.clone(), d.grown_line(r.key)));
        let task = Task {
            id: next_id(),
            key: d.key(),
            query: self.query.clone(),
            cancel: Cancel::default(),
        };
        let (id, key, query, cancel, s) = (
            task.id,
            task.key,
            task.query.clone(),
            task.cancel.clone(),
            s.clone(),
        );
        self.task = Some(task);
        jobs.spawn(
            move |_| {
                let lines = scan(&s, &m, &old, from, &cancel);
                let done = (!cancel.is_cancelled()).then(|| Done {
                    key,
                    query,
                    hidden: Arc::new(Hidden::except(lines.iter().copied())),
                    lines: Arc::new(lines),
                });
                Msg::Filtered(Filtered { id, done })
            },
            move || Msg::Filtered(Filtered { id, done: None }),
        );
    }

    fn cancel(&mut self) {
        if let Some(t) = self.task.take() {
            t.cancel.cancel();
        }
    }

    /// Eşleşen satır sayısı; henüz bilinmiyorsa `None`.
    pub fn count(&self) -> Option<usize> {
        self.result.as_ref().map(|r| r.lines.len())
    }
    /// Gösterilecek hiçbir satır yok.
    pub fn is_empty(&self) -> bool {
        self.count() == Some(0)
    }
}

impl Drop for LineFilter {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl App {
    pub fn on_filtered(&mut self, r: Filtered) {
        let tabs = self.ws.panes.iter_mut().flat_map(|p| &mut p.tabs);
        for f in tabs.filter_map(|t| t.filter.as_mut()) {
            // Görev çökse de numarası kalır; aynı içerik yeniden taranıp yine çökmesin.
            if f.task.as_ref().is_some_and(|t| t.id == r.id) && r.done.is_some() {
                f.task = None;
                f.result = r.done;
                f.shown = false;
                return;
            }
        }
    }

    pub fn toggle_filter(&mut self) {
        if self.ws.active_tab().is_some_and(|t| t.filter.is_some()) {
            return self.close_filter(self.ws.focused);
        }
        let pattern = self.selected_line_text().unwrap_or_default();
        if let Some((tab, _)) = self.ws.active_mut() {
            let mut f = LineFilter::default();
            f.focus = true;
            f.query.pattern = pattern;
            tab.filter = Some(f);
            self.focus_editor = false;
        }
    }

    pub fn close_filter(&mut self, pane: usize) {
        if let Some(t) = self.ws.panes.get_mut(pane).and_then(|p| p.tabs.get_mut(p.active)) {
            t.filter = None;
            t.view.set_filter_if_changed(None);
        }
        self.focus_editor = true;
    }

    /// Bölmedeki etkin sekmenin belgesi ve satır sayısı.
    pub fn filter_total(&self, id: DocId) -> usize {
        self.ws
            .docs
            .get(&id)
            .map_or(0, |d| d.buffer.snapshot().line_count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    #[test]
    fn scan_continues_from_the_last_line() {
        let m = Matcher::new(&Query {
            pattern: "a".into(),
            ..Default::default()
        })
        .unwrap();
        let c = Cancel::default();
        let s = Buffer::from_bytes("aa a\nb\nxa\nc\na".into()).snapshot();
        assert_eq!(scan(&s, &m, &[], 0, &c), [0, 2, 4]);
        assert_eq!(scan(&s, &m, &[0, 2, 3], 3, &c), [0, 2, 4]);
        assert_eq!(scan(&s, &m, &[0, 2, 4], 4, &c), [0, 2, 4]);
    }
}
