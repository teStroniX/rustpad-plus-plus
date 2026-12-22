//! Büyük bloklarda konumların arka planda yeni satırlarına taşınması.
//!
//! Sıralama gibi işlemler bütün belgeyi tek blokta değiştirir; satırları eşlemek yüz megabaytlarda
//! saniyeler sürer. İş sürerken gelen düzenlemeler sıraya eklenir, sonuç güncel metne yerleşir.
use crate::app::App;
use crate::diff::{Remap, clamp_pos, map_pos};
use crate::documents::{DocId, DocKey};
use crate::jobs::Msg;
use rp_editor::EditSpan;
use rp_text::{Selection, Snapshot};
use std::ops::Range;

/// (konum, eklenen metnin ardına mı geçer)
pub type Place = (usize, bool);

/// Taşınan şey ve taşınana dek görünen geçici hali; kullanıcı bunu değiştirdiyse sonuç bırakılır.
pub enum Target {
    Marks { pane: usize },
    Carets { pane: usize, shown: Vec<Selection> },
    Bounds { shown: Range<usize> },
}

pub struct Item {
    pub target: Target,
    pub places: Vec<Place>,
}

#[derive(Clone)]
pub enum Step {
    Mapped {
        spans: Vec<EditSpan>,
        before: Snapshot,
        after: Snapshot,
        known: Vec<(usize, usize)>,
    },
    /// Tek karede birden çok düzenleme; aradaki metinler bilinmez.
    Shifted(Vec<EditSpan>),
}

pub struct Relocation {
    id: u64,
    doc: DocId,
    generation: u32,
    /// Vazgeçilen öğe `None` olur; sıra numaraları süren iş için korunur.
    items: Vec<Option<Item>>,
    steps: Vec<Step>,
    /// Son adımdan sonraki metin.
    last: Snapshot,
}

/// Süren taşımalar.
#[derive(Default)]
pub struct Relocations {
    next: u64,
    list: Vec<Relocation>,
}

impl Relocations {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    fn items(&self, doc: DocId) -> impl Iterator<Item = &Item> {
        let of_doc = self.list.iter().filter(move |r| r.doc == doc);
        of_doc.flat_map(|r| r.items.iter().flatten())
    }
    /// Bölmenin imleci zaten yolda mı?
    pub fn has_carets(&self, doc: DocId, pane: usize) -> bool {
        self.items(doc)
            .any(|i| matches!(i.target, Target::Carets { pane: p, .. } if p == pane))
    }
    pub fn has_bounds(&self, doc: DocId) -> bool {
        self.items(doc).any(|i| matches!(i.target, Target::Bounds { .. }))
    }
    pub fn forget_marks(&mut self, doc: DocId, pane: usize) {
        for i in self
            .list
            .iter_mut()
            .filter(|r| r.doc == doc)
            .flat_map(|r| &mut r.items)
        {
            i.take_if(|i| matches!(i.target, Target::Marks { pane: p } if p == pane));
        }
    }
}

/// Konumları adımların hepsinden geçirir.
fn follow(places: &mut [Option<Vec<Place>>], steps: &[Step]) {
    for step in steps {
        let mut each = |f: &dyn Fn(Place) -> usize| {
            for p in places.iter_mut().flatten().flatten() {
                p.0 = f(*p);
            }
        };
        match step {
            Step::Mapped {
                spans,
                before,
                after,
                known,
            } => {
                let m = Remap::new(spans, before, after, known);
                each(&|(p, behind)| m.map(p, behind));
            }
            Step::Shifted(spans) => each(&|(p, _)| map_pos(p, spans)),
        }
    }
}

impl App {
    pub fn relocate(&mut self, key: DocKey, items: Vec<Item>, step: Step, last: Snapshot) {
        let r = &mut self.relocations;
        r.next += 1;
        let id = r.next;
        r.list.push(Relocation {
            id,
            doc: key.id,
            generation: key.generation,
            items: items.into_iter().map(Some).collect(),
            steps: vec![step],
            last,
        });
        self.spawn_relocation(id);
    }

    fn spawn_relocation(&self, id: u64) {
        let Some(r) = self.relocations.list.iter().find(|r| r.id == id) else {
            return;
        };
        let steps = r.steps.clone();
        let mut places: Vec<_> = r
            .items
            .iter()
            .map(|i| i.as_ref().map(|i| i.places.clone()))
            .collect();
        self.jobs.spawn(
            move |_| {
                follow(&mut places, &steps);
                Msg::Relocated {
                    id,
                    result: Some((steps.len(), places)),
                }
            },
            move || Msg::Relocated { id, result: None },
        );
    }

    /// Belgesi giden taşımaları ve kullanıcının değiştirdiği geçici konumları bırakır.
    pub fn check_relocations(&mut self) {
        let Self {
            relocations,
            ws,
            find,
            ..
        } = self;
        relocations.list.retain_mut(|r| {
            let Some(d) = ws.docs.get(&r.doc).filter(|d| d.generation == r.generation) else {
                return false;
            };
            for i in &mut r.items {
                i.take_if(|i| match &i.target {
                    Target::Marks { .. } => false,
                    Target::Carets { pane, shown } => ws
                        .panes
                        .get(*pane)
                        .and_then(|p| p.tabs.iter().find(|t| t.doc == r.doc))
                        .is_none_or(|t| t.view.selections() != shown),
                    Target::Bounds { shown } => find.bounds_for(d.key()).as_ref() != Some(shown),
                });
            }
            true
        });
    }

    /// `pane` belgeyi düzenledi: süren taşımalar bu adımdan da geçecek.
    pub fn extend_relocations(&mut self, pane: usize, before: DocKey, steps: &[Vec<EditSpan>]) {
        let Self {
            relocations,
            ws,
            find,
            ..
        } = self;
        let Some(d) = ws.docs.get(&before.id).filter(|_| !steps.is_empty()) else {
            return;
        };
        let now = d.buffer.snapshot();
        for r in relocations.list.iter_mut().filter(|r| r.doc == before.id) {
            if let [spans] = steps {
                r.steps.push(Step::Mapped {
                    spans: spans.clone(),
                    before: r.last.clone(),
                    after: now.clone(),
                    known: d.moves_from(before.revision),
                });
            } else {
                r.steps.extend(steps.iter().cloned().map(Step::Shifted));
            }
            r.last = now.clone();
            for i in &mut r.items {
                // Düzenlemeyi yapan bölmenin imleci artık kullanıcınındır.
                i.take_if(|i| matches!(i.target, Target::Carets { pane: p, .. } if p == pane));
                match i.as_mut().map(|i| &mut i.target) {
                    Some(Target::Carets { pane, shown }) => {
                        let tabs = ws.panes.get(*pane).map(|p| &p.tabs);
                        if let Some(t) = tabs.and_then(|t| t.iter().find(|t| t.doc == before.id)) {
                            *shown = t.view.selections().to_vec();
                        }
                    }
                    Some(Target::Bounds { shown }) => {
                        if let Some(b) = find.bounds_for(d.key()) {
                            *shown = b;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn on_relocated(&mut self, id: u64, result: Option<(usize, Vec<Option<Vec<Place>>>)>) {
        self.check_relocations();
        let Some(i) = self.relocations.list.iter().position(|r| r.id == id) else {
            return;
        };
        let r = &mut self.relocations.list[i];
        // İş çöktüyse yer imleri kaybolmasın: eski konumlarına en yakın yerde kalırlar.
        if let Some((done, places)) = result {
            for (i, p) in r.items.iter_mut().zip(places) {
                if let (Some(i), Some(p)) = (i, p) {
                    i.places = p;
                }
            }
            r.steps.drain(..done);
            if !r.steps.is_empty() {
                self.spawn_relocation(id);
                return;
            }
        }
        let r = self.relocations.list.remove(i);
        let Some(d) = self.ws.docs.get(&r.doc) else {
            return;
        };
        let s = d.buffer.snapshot();
        let at = |p: &Place| clamp_pos(&s, p.0);
        for Item { target, places } in r.items.into_iter().flatten() {
            let pane = match target {
                Target::Bounds { .. } => {
                    let start = at(&places[0]);
                    self.find.bounds = Some(start..at(&places[1]).max(start));
                    continue;
                }
                Target::Marks { pane } | Target::Carets { pane, .. } => pane,
            };
            // Sekme bu arada diğer bölmeye taşınmış olabilir.
            let here = self
                .ws
                .panes
                .get(pane)
                .is_some_and(|p| p.tabs.iter().any(|t| t.doc == r.doc));
            let tab = if here {
                self.ws.panes[pane].tabs.iter_mut().find(|t| t.doc == r.doc)
            } else {
                self.ws.tabs_of(r.doc).next()
            };
            let Some(tab) = tab else { continue };
            if matches!(target, Target::Marks { .. }) {
                let line = |p: &Place| s.line_start(s.line_of(at(p))).unwrap_or(0);
                let all = tab.view.bookmarks().iter().copied();
                let all = all.chain(places.iter().map(line)).collect();
                tab.view.set_bookmarks(all);
            } else {
                let pairs = places.as_chunks::<2>().0.iter();
                let sel = |p: &[Place; 2]| Selection {
                    anchor: at(&p[0]),
                    head: at(&p[1]),
                };
                tab.view.set_selections(pairs.map(sel).collect());
            }
        }
        self.backup.touch();
    }
}
