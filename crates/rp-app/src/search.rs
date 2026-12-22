//! Bul/değiştir durumu ve arka plan aramaları.
use crate::diff;
use crate::documents::{DocId, DocKey};
use crate::jobs::{Jobs, Msg};
use rp_search::{Cancel, Matcher, Query, SearchError};
use rp_text::{Edit, Snapshot};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Saklanan (vurgulanan) eşleşme üst sınırı; sayım bundan bağımsız sürer.
pub const MAX_MATCHES: usize = 100_000;
const FLUSH: Duration = Duration::from_millis(200);
/// Yazarken her tuşta tüm belge yeniden taranmasın.
const EDIT_DEBOUNCE: Duration = Duration::from_millis(150);

pub enum SearchMsg {
    /// Taramanın yeni bulduğu eşleşmeler ve toplam sayı.
    Found {
        id: u64,
        new: Vec<Range<usize>>,
        total: usize,
        done: bool,
    },
    Jump {
        id: u64,
        key: DocKey,
        found: Option<(Range<usize>, bool)>,
    },
    /// Seçim eşleşme ise düzenlemesi.
    ReplaceOne {
        id: u64,
        key: DocKey,
        edit: Option<Edit>,
    },
    ReplaceAll {
        id: u64,
        key: DocKey,
        edits: Option<Vec<Edit>>,
    },
}

pub struct Results {
    pub key: DocKey,
    query: Query,
    bounds: Option<Range<usize>>,
    pub matches: Vec<Range<usize>>,
    pub total: usize,
    pub done: bool,
}

#[derive(Default)]
struct Task {
    id: u64,
    cancel: Cancel,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub show_replace: bool,
    pub query: Query,
    pub replacement: String,
    pub wrap: bool,
    /// "Seçim içinde" açıkken aranan aralık; düzenlemelerle kayar.
    pub bounds: Option<Range<usize>>,
    /// Bu belgeye ait aralık.
    pub bounds_doc: Option<DocId>,
    /// Çubuk kapalıyken de vurgular kalsın.
    pub mark_all: bool,
    pub focus: bool,
    pub error: Option<SearchError>,
    pub not_found: bool,
    pub wrapped: bool,
    pub results: Option<Results>,
    /// Yazarken aramanın başladığı yer.
    pub origin: usize,
    scan: Task,
    jump: Task,
    next_id: u64,
    edited_at: Option<Instant>,
    /// Vurgular her değiştiğinde artar.
    version: u64,
}

impl Find {
    pub fn new() -> Self {
        Self {
            wrap: true,
            ..Default::default()
        }
    }
    fn task(&mut self) -> Task {
        self.next_id += 1;
        Task {
            id: self.next_id,
            cancel: Cancel::default(),
        }
    }
    pub fn active(&self) -> bool {
        (self.open || self.mark_all) && !self.query.pattern.is_empty()
    }
    pub fn matcher(&mut self) -> Option<Matcher> {
        if self.query.pattern.is_empty() {
            self.error = None;
            return None;
        }
        match Matcher::new(&self.query) {
            Ok(m) => {
                self.error = None;
                Some(m)
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }
    pub fn bounds_for(&self, key: DocKey) -> Option<Range<usize>> {
        self.bounds.clone().filter(|_| self.bounds_doc == Some(key.id))
    }
    /// Belgenin görünümlerinde gösterilecek vurgu sürümü; 0 vurgu yok demektir.
    pub fn highlight_version(&self, doc: DocId) -> u64 {
        match &self.results {
            Some(r) if r.key.id == doc => self.version + 1,
            _ => 0,
        }
    }
    pub fn is_scanning(&self) -> bool {
        self.results.as_ref().is_some_and(|r| !r.done)
    }

    /// Sonuçlar güncel değilse yeniden tarar. Beklemek gerekiyorsa kalan süreyi döndürür.
    pub fn refresh(&mut self, jobs: &Jobs, key: DocKey, s: &Snapshot) -> Option<Duration> {
        if !self.active() {
            self.stop();
            self.results = None;
            self.error = None;
            return None;
        }
        let bounds = self.bounds_for(key);
        let same_query = |r: &Results| r.query == self.query && r.bounds == bounds;
        if let Some(r) = &self.results
            && same_query(r)
        {
            if r.key == key {
                return None;
            }
            // Yalnızca içerik değişti: kısa süre eski (kaydırılmış) vurgular kalır.
            if (r.key.id, r.key.generation) == (key.id, key.generation) {
                let since = self.edited_at.get_or_insert_with(Instant::now).elapsed();
                if since < EDIT_DEBOUNCE {
                    return Some(EDIT_DEBOUNCE - since);
                }
            }
        }
        // Aynı arama tazelenirken eski vurgular ilk sonuca dek kalır; titreme olmaz.
        let refreshing = self
            .results
            .as_ref()
            .is_some_and(|r| same_query(r) && r.key.id == key.id);
        if !refreshing {
            self.version += 1;
        }
        self.edited_at = None;
        self.stop();
        self.results = None;
        let matcher = self.matcher()?;
        self.scan = self.task();
        self.results = Some(Results {
            key,
            query: self.query.clone(),
            bounds: bounds.clone(),
            matches: vec![],
            total: 0,
            done: false,
        });
        let (id, cancel, s) = (self.scan.id, self.scan.cancel.clone(), s.clone());
        jobs.spawn(
            move |jobs| {
                let range = bounds.unwrap_or(0..s.len());
                let (new, total) = scan(&matcher, &s, range, &cancel, |new, total| {
                    jobs.send(Msg::Search(SearchMsg::Found {
                        id,
                        new,
                        total,
                        done: false,
                    }));
                });
                Msg::Search(SearchMsg::Found {
                    id,
                    new,
                    total,
                    done: true,
                })
            },
            move || {
                Msg::Search(SearchMsg::Found {
                    id,
                    new: vec![],
                    total: 0,
                    done: true,
                })
            },
        );
        None
    }
    fn stop(&mut self) {
        self.scan.cancel.cancel();
    }
    /// Tarama sonucu; eski taramaların iletileri atılır.
    pub fn on_found(&mut self, id: u64, new: Vec<Range<usize>>, total: usize, done: bool) {
        if id == self.scan.id
            && !self.scan.cancel.is_cancelled()
            && let Some(r) = &mut self.results
        {
            self.version += 1;
            r.matches.extend(new);
            r.total = total;
            r.done = done;
        }
    }
    /// Belge düzenlendi: vurgular ve arama aralığı kaydırılır, süren tarama durur.
    pub fn on_edit(&mut self, before: DocKey, edits: &[Edit]) {
        if self.bounds_doc == Some(before.id)
            && let Some(b) = &mut self.bounds
        {
            *b = diff::map_pos(b.start, edits)..diff::map_pos(b.end, edits);
            if let Some(r) = &mut self.results {
                r.bounds = Some(b.clone());
            }
        }
        if let Some(r) = &mut self.results
            && r.key.id == before.id
        {
            self.version += 1;
            diff::map_ranges(&mut r.matches, edits);
            if !r.done {
                self.stop();
                self.results = None;
            }
        }
    }

    pub fn start_jump(&mut self, jobs: &Jobs, key: DocKey, s: Snapshot, from: Range<usize>, forward: bool) {
        self.jump.cancel.cancel();
        self.not_found = false;
        self.wrapped = false;
        let Some(m) = self.matcher() else { return };
        self.jump = self.task();
        let (id, cancel, wrap) = (self.jump.id, self.jump.cancel.clone(), self.wrap);
        let bounds = self.bounds_for(key).unwrap_or(0..s.len());
        jobs.spawn(
            move |_| {
                Msg::Search(SearchMsg::Jump {
                    id,
                    key,
                    found: find_from(&m, &s, from, forward, bounds, wrap, &cancel),
                })
            },
            move || Msg::Search(SearchMsg::Jump { id, key, found: None }),
        );
    }
    pub fn is_current_jump(&self, id: u64) -> bool {
        id == self.jump.id && !self.jump.cancel.is_cancelled()
    }
    pub fn cancel_jump(&mut self) {
        self.jump.cancel.cancel();
    }
    pub fn start_replace_one(&mut self, jobs: &Jobs, key: DocKey, s: Snapshot, sel: Range<usize>) {
        self.jump.cancel.cancel();
        let Some(m) = self.matcher() else { return };
        self.jump = self.task();
        let (id, cancel, with) = (self.jump.id, self.jump.cancel.clone(), self.replacement.clone());
        let inside = self
            .bounds_for(key)
            .is_none_or(|b| b.start <= sel.start && sel.end <= b.end);
        jobs.spawn(
            move |_| {
                let hit = inside && m.find_next(&s, sel.start, &cancel).as_ref() == Some(&sel);
                let edit = hit.then(|| Edit {
                    insert: m.expand(&s, sel.clone(), &with),
                    range: sel,
                });
                Msg::Search(SearchMsg::ReplaceOne { id, key, edit })
            },
            move || Msg::Search(SearchMsg::ReplaceOne { id, key, edit: None }),
        );
    }
    pub fn start_replace_all(&mut self, jobs: &Jobs, key: DocKey, s: Snapshot) {
        self.jump.cancel.cancel();
        let Some(m) = self.matcher() else { return };
        self.jump = self.task();
        let (id, cancel, with) = (self.jump.id, self.jump.cancel.clone(), self.replacement.clone());
        let bounds = self.bounds_for(key).unwrap_or(0..s.len());
        jobs.spawn(
            move |_| {
                let edits = m.replace_all(&s, bounds, &with, &cancel);
                Msg::Search(SearchMsg::ReplaceAll { id, key, edits })
            },
            move || Msg::Search(SearchMsg::ReplaceAll { id, key, edits: None }),
        );
    }
}

/// Aralığı tarar; ara sonuçları düzenli aralıkla `flush` ile verir, kalanı döndürür.
fn scan(
    m: &Matcher,
    s: &Snapshot,
    range: Range<usize>,
    cancel: &Cancel,
    mut flush: impl FnMut(Vec<Range<usize>>, usize),
) -> (Vec<Range<usize>>, usize) {
    let (mut new, mut stored, mut total) = (Vec::new(), 0, 0);
    let mut last = Instant::now();
    m.for_each(s, range, cancel, &mut |r| {
        total += 1;
        if stored < MAX_MATCHES {
            stored += 1;
            new.push(r);
        }
        if total % 1024 == 0 && last.elapsed() > FLUSH {
            last = Instant::now();
            flush(std::mem::take(&mut new), total);
        }
        true
    });
    (new, total)
}

/// Seçimden sonraki/önceki eşleşme ve başa sarılıp sarılmadığı.
fn find_from(
    m: &Matcher,
    s: &Snapshot,
    sel: Range<usize>,
    forward: bool,
    bounds: Range<usize>,
    wrap: bool,
    c: &Cancel,
) -> Option<(Range<usize>, bool)> {
    let inside = |r: &Range<usize>| bounds.start <= r.start && r.end <= bounds.end;
    // Boş eşleşmede (ör. `^`) yerinde saymamak için bir karakter atlanır.
    let stuck = |r: &Range<usize>| sel.is_empty() && *r == sel;
    let first = if forward {
        let from = sel.end.max(bounds.start);
        let mut r = m.find_next(s, from, c);
        if r.as_ref().is_some_and(stuck) {
            let mut p = from + 1;
            while s.byte_at(p).is_some_and(|b| b & 0xC0 == 0x80) {
                p += 1;
            }
            r = (p <= s.len()).then(|| m.find_next(s, p, c)).flatten();
        }
        r
    } else {
        let before = sel.start.min(bounds.end);
        let mut r = m.find_prev(s, before, c);
        if r.as_ref().is_some_and(stuck) {
            r = before
                .checked_sub(1)
                .and_then(|p| m.find_prev(s, diff::clamp_pos(s, p), c));
        }
        r
    };
    if let Some(r) = first.filter(inside) {
        return Some((r, false));
    }
    if !wrap || c.is_cancelled() {
        return None;
    }
    let r = if forward {
        m.find_next(s, bounds.start, c)
    } else {
        m.find_prev(s, bounds.end, c)
    };
    r.filter(inside).map(|r| (r, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(revision: u64) -> DocKey {
        DocKey {
            id: DocId(1),
            generation: 0,
            revision,
        }
    }
    fn find() -> (Find, Jobs, std::sync::mpsc::Receiver<Msg>) {
        let (jobs, rx) = Jobs::new(egui::Context::default());
        let f = Find {
            open: true,
            query: Query {
                pattern: "a".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        (f, jobs, rx)
    }

    #[test]
    fn stale_results_are_dropped() {
        let (mut f, jobs, _rx) = find();
        let s = rp_text::Buffer::from_bytes(b"aaa".to_vec()).snapshot();
        f.refresh(&jobs, key(0), &s);
        let old = f.scan.id;
        f.query.pattern = "b".into();
        f.refresh(&jobs, key(0), &s);
        assert_ne!(old, f.scan.id);
        f.on_found(old, std::iter::once(0..1).collect(), 1, true);
        assert_eq!(f.results.as_ref().unwrap().total, 0);
        f.on_found(f.scan.id, std::iter::once(0..1).collect(), 1, true);
        assert_eq!(f.results.as_ref().unwrap().total, 1);
    }

    #[test]
    fn edit_shifts_highlights_and_bounds() {
        let (mut f, jobs, _rx) = find();
        let s = rp_text::Buffer::from_bytes(b"a a a".to_vec()).snapshot();
        f.bounds = Some(2..5);
        f.bounds_doc = Some(DocId(1));
        f.refresh(&jobs, key(0), &s);
        f.on_found(f.scan.id, vec![2..3, 4..5], 2, true);
        let e = Edit {
            range: 0..0,
            insert: b"xx".to_vec(),
        };
        f.on_edit(key(0), &[e]);
        assert_eq!(f.bounds, Some(4..7));
        assert_eq!(f.results.as_ref().unwrap().matches, [4..5, 6..7]);
        // Yeni sürüm hemen değil, kısa beklemeden sonra taranır.
        assert!(f.refresh(&jobs, key(1), &s).is_some());
        std::thread::sleep(EDIT_DEBOUNCE);
        assert!(f.refresh(&jobs, key(1), &s).is_none());
        assert_eq!(f.results.as_ref().unwrap().key, key(1));
    }

    #[test]
    fn typing_during_a_scan_keeps_matches_and_debounce() {
        let (mut f, jobs, _rx) = find();
        let s = rp_text::Buffer::from_bytes(b"a a a".to_vec()).snapshot();
        let insert = || Edit {
            range: 0..0,
            insert: b"x".to_vec(),
        };
        f.refresh(&jobs, key(0), &s);
        // Tarama sürüyor; şimdiye dek iki eşleşme geldi.
        f.on_found(f.scan.id, vec![0..1, 2..3], 2, false);
        f.on_edit(key(0), &[insert()]);
        assert_eq!(f.results.as_ref().unwrap().matches, [1..2, 3..4]);
        let old = f.scan.id;
        assert!(f.refresh(&jobs, key(1), &s).is_some());
        // Her düzenleme beklemeyi yeniden başlatır.
        std::thread::sleep(EDIT_DEBOUNCE * 2 / 3);
        f.on_edit(key(1), &[insert()]);
        std::thread::sleep(EDIT_DEBOUNCE * 2 / 3);
        assert!(f.refresh(&jobs, key(2), &s).is_some());
        assert_eq!(f.scan.id, old);
        std::thread::sleep(EDIT_DEBOUNCE);
        assert!(f.refresh(&jobs, key(2), &s).is_none());
        // Yeni tarama ilk sonucunu verene dek eskiler görünür ve kaymayı sürdürür.
        f.on_edit(key(2), &[insert()]);
        assert_eq!(f.results.as_ref().unwrap().matches, [3..4, 5..6]);
        std::thread::sleep(EDIT_DEBOUNCE);
        f.refresh(&jobs, key(3), &s);
        f.on_found(f.scan.id, vec![4..5, 6..7, 8..9], 3, true);
        let r = f.results.as_ref().unwrap();
        assert_eq!((r.matches.len(), r.total, r.done), (3, 3, true));
    }

    #[test]
    fn empty_pattern_searches_nothing() {
        let (mut f, jobs, _rx) = find();
        f.query.pattern.clear();
        let s = rp_text::Buffer::default().snapshot();
        assert!(f.refresh(&jobs, key(0), &s).is_none());
        assert!(f.results.is_none() && f.error.is_none());
    }
}
