//! Bul/değiştir durumu ve arka plan aramaları.
use crate::diff;
use crate::documents::{DocId, DocKey};
use crate::jobs::{Jobs, Msg};
use rp_editor::EditSpan;
use rp_search::{Cancel, Matcher, Query, Replacements, SearchError};
use rp_text::{Edit, Snapshot};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Saklanan (vurgulanan) eşleşme üst sınırı; sayım bundan bağımsız sürer.
pub const MAX_MATCHES: usize = 100_000;
const FLUSH: Duration = Duration::from_millis(200);
/// Yazarken her tuşta tüm belge yeniden taranmasın.
/// Sınırdan sonraki eşleşmelerin yeri bu aralıkla not edilir; sıra numarası buradan sayılır.
const MARK_EVERY: usize = 1024;
/// Görünen aralığın iki yanında vurgulanan pay.
const MARGIN: usize = 64 * 1024;
/// Sıra numarası için en çok bu kadar geriden sayılır.
const COUNT_BACK: usize = 64 << 20;
const EDIT_DEBOUNCE: Duration = Duration::from_millis(150);

pub enum SearchMsg {
    /// Taramanın yeni bulduğu eşleşmeler ve toplam sayı.
    Found {
        id: u64,
        new: Vec<Range<usize>>,
        marks: Vec<usize>,
        total: usize,
        done: bool,
    },
    /// Saklama sınırını aşan aramada görünen yerin eşleşmeleri.
    Window {
        id: u64,
        pane: usize,
        pieces: Vec<Piece>,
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
        result: Option<Replacements>,
        /// Yeni yerleri istenen konumlar.
        positions: Vec<usize>,
    },
}

/// Görünen aralığın taranmış bir parçası.
#[derive(Debug)]
pub struct Piece {
    range: Range<usize>,
    matches: Vec<Range<usize>>,
    /// İlk eşleşmenin belgedeki sırası; uzaksa sayılmaz.
    first: Option<usize>,
}

#[derive(Default)]
struct Window {
    /// Sonuçların taraması; başka taramaya aitse eskidir ama yenisi gelene dek gösterilir.
    scan: u64,
    wanted: Vec<Range<usize>>,
    task: Task,
    pieces: Vec<Piece>,
}

pub struct Results {
    pub key: DocKey,
    query: Query,
    bounds: Option<Range<usize>>,
    pub matches: Vec<Range<usize>>,
    pub total: usize,
    pub done: bool,
    /// Sınırdan sonra her `MARK_EVERY` eşleşmeden birinin başlangıcı.
    marks: Vec<usize>,
    /// Eşleşmeler önceki sürümden kaydırıldı; ilk yeni sonuçla değişir.
    stale: bool,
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
    /// Aramanın en son koyduğu veya başladığı seçim; farklıysa imleci kullanıcı taşımıştır.
    pub seen: Option<(DocId, Range<usize>)>,
    windows: [Window; 2],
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
        // Aynı belgede aynı arama tazelenirken eski vurgular ilk sonuca dek kalır; titreme olmaz.
        let old = self
            .results
            .take()
            .filter(|r| same_query(r) && (r.key.id, r.key.generation) == (key.id, key.generation));
        if old.is_none() {
            self.version += 1;
            self.windows = Default::default();
        }
        self.edited_at = None;
        self.stop();
        let matcher = self.matcher()?;
        self.scan = self.task();
        let (matches, total, stale) = old.map_or((vec![], 0, false), |r| (r.matches, r.total, true));
        self.results = Some(Results {
            key,
            query: self.query.clone(),
            bounds: bounds.clone(),
            matches,
            total,
            done: false,
            marks: vec![],
            stale,
        });
        let (id, cancel, s) = (self.scan.id, self.scan.cancel.clone(), s.clone());
        jobs.spawn(
            move |jobs| {
                let range = bounds.unwrap_or(0..s.len());
                let send = |f: Found, done| {
                    Msg::Search(SearchMsg::Found {
                        id,
                        new: f.new,
                        marks: f.marks,
                        total: f.total,
                        done,
                    })
                };
                let last = scan(&matcher, &s, range, &cancel, |f| jobs.send(send(f, false)));
                send(last, true)
            },
            move || {
                Msg::Search(SearchMsg::Found {
                    id,
                    new: vec![],
                    marks: vec![],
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
    pub fn on_found(&mut self, id: u64, new: Vec<Range<usize>>, marks: Vec<usize>, total: usize, done: bool) {
        if id == self.scan.id
            && !self.scan.cancel.is_cancelled()
            && let Some(r) = &mut self.results
        {
            self.version += 1;
            if std::mem::take(&mut r.stale) {
                r.matches.clear();
            }
            r.matches.extend(new);
            r.marks.extend(marks);
            r.total = total;
            r.done = done;
        }
    }
    /// Belge düzenlendi: vurgular ve arama aralığı kaydırılır, süren tarama durur.
    pub fn on_edit(&mut self, before: DocKey, edits: &[EditSpan]) {
        if self.bounds_doc == Some(before.id)
            && let Some(b) = &mut self.bounds
        {
            *b = diff::map_pos(b.start, edits)..diff::map_pos(b.end, edits);
            if let Some(r) = &mut self.results
                && r.key.id == before.id
            {
                r.bounds = Some(b.clone());
            }
        }
        if let Some(r) = &mut self.results
            && r.key.id == before.id
        {
            self.version += 1;
            diff::map_ranges(&mut r.matches, edits);
            for p in self.windows.iter_mut().flat_map(|w| &mut w.pieces) {
                diff::map_ranges(&mut p.matches, edits);
                p.first = None;
            }
            // Kaydırılan sonuçlar hiçbir sürümün tam sonucu değildir; geri alınsa da yeniden taranır.
            r.key.revision = u64::MAX;
            r.stale = true;
            self.edited_at = Some(Instant::now());
            self.stop();
        }
    }

    /// Saklama sınırını aşan aramada `visible` aralıklarının eşleşmelerini arka planda bulur.
    pub fn look_at(&mut self, jobs: &Jobs, pane: usize, key: DocKey, s: &Snapshot, visible: &[Range<usize>]) {
        let (Some(r), Some(w)) = (&self.results, self.windows.get(pane)) else {
            return;
        };
        let stored = r.matches.last().map_or(0, |m| m.end);
        if r.key != key || r.stale || r.total <= r.matches.len() {
            return;
        }
        let beyond: Vec<_> = visible.iter().filter(|v| v.end > stored).cloned().collect();
        let covers = |v: &Range<usize>| w.wanted.iter().any(|c| c.start <= v.start && v.end <= c.end);
        if beyond.is_empty() || (w.scan == self.scan.id && beyond.iter().all(covers)) {
            return;
        }
        let bounds = r.bounds.clone().unwrap_or(0..s.len());
        let wanted: Vec<Range<usize>> = beyond
            .iter()
            .map(|v| v.start.saturating_sub(MARGIN)..v.end.saturating_add(MARGIN).min(s.len()))
            .collect();
        // (parça, saymaya başlanacak yer, oradaki eşleşmenin sırası)
        let mut plan = vec![];
        for p in &wanted {
            let start = p.start.max(stored).max(bounds.start);
            let i = r.marks.partition_point(|&m| m <= start);
            let (from, index) = match i.checked_sub(1) {
                Some(i) => (r.marks[i], r.matches.len() + i * MARK_EVERY),
                None => (stored, r.matches.len()),
            };
            let near = start.saturating_sub(from) <= COUNT_BACK;
            let from = if near { from } else { diff::clamp_pos(s, start) };
            plan.push((start..p.end.min(bounds.end), from, near.then_some(index)));
        }
        let (scan, task) = (self.scan.id, self.task());
        let Some(m) = self.matcher() else { return };
        let (id, cancel, s) = (task.id, task.cancel.clone(), s.clone());
        let w = &mut self.windows[pane];
        w.task.cancel.cancel();
        (w.scan, w.wanted, w.task) = (scan, wanted, task);
        jobs.spawn(
            move |_| {
                let pieces = plan
                    .into_iter()
                    .map(|(range, from, index)| {
                        let (mut skipped, mut matches) = (0, vec![]);
                        m.for_each(&s, from..range.end.max(from), &cancel, &mut |r| {
                            if r.end <= range.start {
                                skipped += 1;
                            } else {
                                matches.push(r);
                            }
                            true
                        });
                        Piece {
                            range,
                            matches,
                            first: index.map(|i| i + skipped),
                        }
                    })
                    .collect();
                Msg::Search(SearchMsg::Window { id, pane, pieces })
            },
            move || {
                Msg::Search(SearchMsg::Window {
                    id,
                    pane,
                    pieces: vec![],
                })
            },
        );
    }
    pub fn on_window(&mut self, id: u64, pane: usize, pieces: Vec<Piece>) {
        if let Some(w) = self.windows.get_mut(pane).filter(|w| w.task.id == id)
            // Bu sırada düzenlenen belgede konumlar tutmaz.
            && w.scan == self.scan.id
            && self.results.as_ref().is_some_and(|r| !r.stale)
        {
            w.pieces = pieces;
            self.version += 1;
        }
    }
    /// Bölmede vurgulanacak eşleşmeler, sıralı.
    pub fn highlights(&self, pane: usize) -> Vec<Range<usize>> {
        let Some(r) = &self.results else {
            return vec![];
        };
        let mut out = r.matches.clone();
        for p in self.windows.get(pane).iter().flat_map(|w| &w.pieces) {
            let end = out.last().map_or(0, |m| m.end);
            out.extend(p.matches.iter().filter(|m| m.start >= end).cloned());
        }
        out
    }
    /// Seçili eşleşmenin 0 tabanlı sırası; bilinmiyorsa `None`.
    pub fn ordinal(&self, pane: usize, sel: &Range<usize>) -> Option<usize> {
        let r = self.results.as_ref()?;
        let find = |v: &[Range<usize>]| v.binary_search_by_key(&sel.start, |m| m.start).ok();
        if let Some(i) = find(&r.matches) {
            return Some(i);
        }
        let pieces = &self.windows.get(pane)?.pieces;
        pieces.iter().find_map(|p| {
            let i = find(&p.matches)?;
            (p.range.start < p.matches[i].end).then_some(p.first? + i)
        })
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
    pub fn start_replace_all(&mut self, jobs: &Jobs, key: DocKey, s: Snapshot, positions: Vec<usize>) {
        self.jump.cancel.cancel();
        let Some(m) = self.matcher() else { return };
        self.jump = self.task();
        let (id, cancel, with) = (self.jump.id, self.jump.cancel.clone(), self.replacement.clone());
        let bounds = self.bounds_for(key).unwrap_or(0..s.len());
        jobs.spawn(
            move |_| {
                let result = m.replace_all_mapped(&s, bounds, &with, &positions, &cancel);
                Msg::Search(SearchMsg::ReplaceAll {
                    id,
                    key,
                    result,
                    positions,
                })
            },
            move || {
                Msg::Search(SearchMsg::ReplaceAll {
                    id,
                    key,
                    result: None,
                    positions: vec![],
                })
            },
        );
    }
}

#[derive(Default)]
struct Found {
    new: Vec<Range<usize>>,
    marks: Vec<usize>,
    total: usize,
}

/// Aralığı tarar; ara sonuçları düzenli aralıkla `flush` ile verir, kalanı döndürür.
fn scan(
    m: &Matcher,
    s: &Snapshot,
    range: Range<usize>,
    cancel: &Cancel,
    mut flush: impl FnMut(Found),
) -> Found {
    let mut f = Found::default();
    let mut last = Instant::now();
    m.for_each(s, range, cancel, &mut |r| {
        if f.total < MAX_MATCHES {
            f.new.push(r);
        } else if (f.total - MAX_MATCHES).is_multiple_of(MARK_EVERY) {
            f.marks.push(r.start);
        }
        f.total += 1;
        if f.total.is_multiple_of(1024) && last.elapsed() > FLUSH {
            last = Instant::now();
            let total = f.total;
            flush(std::mem::take(&mut f));
            f.total = total;
        }
        true
    });
    f
}

/// Seçimden sonraki/önceki eşleşme ve başa sarılıp sarılmadığı.
pub fn find_from(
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
        f.on_found(old, std::iter::once(0..1).collect(), vec![], 1, true);
        assert_eq!(f.results.as_ref().unwrap().total, 0);
        f.on_found(f.scan.id, std::iter::once(0..1).collect(), vec![], 1, true);
        assert_eq!(f.results.as_ref().unwrap().total, 1);
    }

    #[test]
    fn edit_shifts_highlights_and_bounds() {
        let (mut f, jobs, _rx) = find();
        let s = rp_text::Buffer::from_bytes(b"a a a".to_vec()).snapshot();
        f.bounds = Some(2..5);
        f.bounds_doc = Some(DocId(1));
        f.refresh(&jobs, key(0), &s);
        f.on_found(f.scan.id, vec![2..3, 4..5], vec![], 2, true);
        let e = Edit {
            range: 0..0,
            insert: b"xx".to_vec(),
        };
        f.on_edit(key(0), &[EditSpan::from(&e)]);
        assert_eq!(f.bounds, Some(4..7));
        assert_eq!(f.results.as_ref().unwrap().matches, [4..5, 6..7]);
        // Yeni sürüm hemen değil, kısa beklemeden sonra taranır.
        assert!(f.refresh(&jobs, key(1), &s).is_some());
        std::thread::sleep(EDIT_DEBOUNCE);
        assert!(f.refresh(&jobs, key(1), &s).is_none());
        assert_eq!(f.results.as_ref().unwrap().key, key(1));
    }

    /// Beklemenin üçte ikisi geçmiş gibi yapar; gerçek uyku yüklü makinede uzayabilir.
    fn wait_a_little(f: &mut Find) {
        f.edited_at = f.edited_at.map(|t| t - EDIT_DEBOUNCE * 2 / 3);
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
        f.on_found(f.scan.id, vec![0..1, 2..3], vec![], 2, false);
        f.on_edit(key(0), &[EditSpan::from(&insert())]);
        assert_eq!(f.results.as_ref().unwrap().matches, [1..2, 3..4]);
        let old = f.scan.id;
        assert!(f.refresh(&jobs, key(1), &s).is_some());
        // Her düzenleme beklemeyi yeniden başlatır.
        wait_a_little(&mut f);
        f.on_edit(key(1), &[EditSpan::from(&insert())]);
        wait_a_little(&mut f);
        assert!(f.refresh(&jobs, key(2), &s).is_some());
        assert_eq!(f.scan.id, old);
        std::thread::sleep(EDIT_DEBOUNCE);
        assert!(f.refresh(&jobs, key(2), &s).is_none());
        // Yeni tarama ilk sonucunu verene dek eskiler görünür ve kaymayı sürdürür.
        f.on_edit(key(2), &[EditSpan::from(&insert())]);
        assert_eq!(f.results.as_ref().unwrap().matches, [3..4, 5..6]);
        std::thread::sleep(EDIT_DEBOUNCE);
        f.refresh(&jobs, key(3), &s);
        f.on_found(f.scan.id, vec![4..5, 6..7, 8..9], vec![], 3, true);
        let r = f.results.as_ref().unwrap();
        assert_eq!((r.matches.len(), r.total, r.done), (3, 3, true));
    }

    #[test]
    fn undone_edit_rescans() {
        let (mut f, jobs, _rx) = find();
        let s = rp_text::Buffer::from_bytes(b"a a".to_vec()).snapshot();
        f.refresh(&jobs, key(0), &s);
        f.on_found(f.scan.id, vec![0..1, 2..3], vec![], 2, true);
        // Eşleşmenin içine yazıldı, sonra geri alındı: sürüm aynı, eşleşme düşmüştü.
        for (range, inserted) in [(0..1, 2), (0..2, 1)] {
            let e = EditSpan {
                range,
                inserted,
                ends_line: false,
            };
            f.on_edit(key(0), &[e]);
        }
        assert!(f.refresh(&jobs, key(0), &s).is_some());
    }

    #[test]
    fn matches_past_the_limit_are_found_where_visible() {
        let (mut f, jobs, rx) = find();
        let n = MAX_MATCHES + 50_000;
        let s = rp_text::Buffer::from_bytes(b"xxxa".repeat(n)).snapshot();
        let pump = |f: &mut Find, done: &dyn Fn(&Find) -> bool| {
            while !done(f) {
                match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                    Msg::Search(SearchMsg::Found {
                        id,
                        new,
                        marks,
                        total,
                        done,
                    }) => f.on_found(id, new, marks, total, done),
                    Msg::Search(SearchMsg::Window { id, pane, pieces }) => f.on_window(id, pane, pieces),
                    _ => panic!(),
                }
            }
        };
        f.refresh(&jobs, key(0), &s);
        pump(&mut f, &|f| f.results.as_ref().unwrap().done);
        let at = |i: usize| i * 4 + 3..i * 4 + 4;
        let i = n - 20_000;
        assert_eq!(f.ordinal(0, &at(i)), None);
        // Saklananların içindeki yer için iş açılmaz.
        let before = f.next_id;
        f.look_at(&jobs, 0, key(0), &s, std::slice::from_ref(&(0..4000)));
        assert_eq!(f.next_id, before);
        let visible = at(i).start..at(i + 50).end;
        f.look_at(&jobs, 0, key(0), &s, std::slice::from_ref(&visible));
        pump(&mut f, &|f| !f.windows[0].pieces.is_empty());
        let shown = f.highlights(0);
        assert!(shown.is_sorted_by_key(|m| m.start));
        assert!((i..i + 50).all(|k| shown.contains(&at(k))));
        assert_eq!(f.ordinal(0, &at(i)), Some(i));
        assert_eq!(f.ordinal(0, &at(7)), Some(7));
        // Küçük kaydırma yeni tarama istemez.
        let before = f.next_id;
        let near = visible.start + 400..visible.end + 400;
        f.look_at(&jobs, 0, key(0), &s, std::slice::from_ref(&near));
        assert_eq!(f.next_id, before);
        assert_eq!(f.highlights(1).len(), MAX_MATCHES);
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
