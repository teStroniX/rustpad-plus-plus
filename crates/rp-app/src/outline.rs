//! Belgenin ana hattı: işlevler, türler ve başlıklar.
use crate::app::App;
use crate::documents::{DocId, DocKey, Document, Goto};
use crate::jobs::Msg;
use crate::pick::{Item, Pick, PickAction, PickKind};
use crate::settings::SidebarView;
use rp_search::Cancel;
use rp_syntax::{Symbol, SymbolKind};
use rp_text::Snapshot;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Daha büyük belgenin ana hattı çıkarılmaz.
pub const MAX_BYTES: usize = 8 << 20;
const PAUSE: Duration = Duration::from_millis(250);

struct Known {
    key: DocKey,
    language: &'static str,
    symbols: Arc<Vec<Symbol>>,
}

#[derive(Default)]
pub struct Outline {
    known: HashMap<DocId, Known>,
    running: Option<(DocKey, Cancel)>,
    /// Son çıkarmanın süresi; uzun sürüyorsa daha seyrek yinelenir.
    took: Duration,
    pending: Option<(DocKey, Instant)>,
    /// Paneldeki süzgeç.
    pub filter: String,
    /// Panelde en son görünür yapılan satır.
    pub seen: Option<(DocId, usize)>,
}

pub struct Outlined {
    key: DocKey,
    language: &'static str,
    symbols: Option<Vec<Symbol>>,
    took: Duration,
}

/// Panelde ya da listede gösterilecek durum.
pub enum Status {
    /// Belge çok büyük.
    TooLarge,
    Working,
    Ready(Arc<Vec<Symbol>>),
}

fn collect(language: rp_syntax::Language, s: &Snapshot, c: &Cancel) -> Option<Vec<Symbol>> {
    if language.name.ends_with("Markdown")
        && let Ok(text) = String::from_utf8(s.read(0..s.len()))
    {
        let mut parents: Vec<u8> = vec![];
        let all = crate::markdown::headings(&text).into_iter();
        let symbol = |(level, name, range): (u8, String, std::ops::Range<usize>)| {
            while parents.last().is_some_and(|p| *p >= level) {
                parents.pop();
            }
            parents.push(level);
            Symbol {
                name,
                kind: SymbolKind::Section,
                line: s.line_of(range.start),
                range,
                depth: parents.len() - 1,
            }
        };
        return Some(all.map(symbol).collect());
    }
    rp_syntax::outline(language, s, &|| c.is_cancelled())
}

/// Satırın içinde bulunduğu bildirim.
pub fn at_line(symbols: &[Symbol], line: usize) -> Option<usize> {
    symbols.partition_point(|s| s.line <= line).checked_sub(1)
}

impl App {
    /// Yalnızca gösterilirken ve belge değişince arka planda çıkarılır.
    pub fn sync_outline(&mut self) {
        let panel = self.settings.sidebar && self.settings.sidebar_view == SidebarView::Outline;
        let listed = self.pick.as_ref().is_some_and(|p| p.kind == PickKind::Symbols);
        let o = &mut self.outline;
        o.known.retain(|id, _| self.ws.docs.contains_key(id));
        if !panel && !listed {
            if let Some((_, c)) = o.running.take() {
                c.cancel();
            }
            return;
        }
        let Some(d) = self.ws.active_doc() else { return };
        let (key, s, language) = (d.key(), d.buffer.snapshot(), d.hl.language());
        let old = o.known.get(&d.id);
        let fresh = old.is_some_and(|k| k.key == key && k.language == language.name);
        if fresh || d.loading || s.len() > MAX_BYTES || !s.index_ready() {
            return;
        }
        if let Some((k, c)) = &o.running {
            if k.id == key.id && k.generation == key.generation {
                return;
            }
            c.cancel();
        }
        if old.is_some_and(|k| k.key.generation == key.generation && k.language == language.name) {
            let since = match o.pending {
                Some((k, at)) if k == key => at,
                _ => o.pending.insert((key, Instant::now())).1,
            };
            let wait = PAUSE.max(o.took * 2);
            if let Some(left) = wait.checked_sub(since.elapsed()).filter(|w| !w.is_zero()) {
                return self.jobs.context().request_repaint_after(left);
            }
        }
        let cancel = Cancel::default();
        o.running = Some((key, cancel.clone()));
        let done = move |symbols, took| {
            Msg::Outlined(Outlined {
                key,
                language: language.name,
                symbols,
                took,
            })
        };
        self.jobs.spawn(
            move |_| {
                let start = Instant::now();
                let symbols = collect(language, &s, &cancel);
                // Tanımı olmayan dilde liste boştur; bırakılan iş sonuç vermez.
                let symbols = symbols.or_else(|| (!cancel.is_cancelled()).then(Vec::new));
                done(symbols, start.elapsed())
            },
            move || done(Some(vec![]), Duration::ZERO),
        );
    }

    pub fn on_outlined(&mut self, m: Outlined) {
        let o = &mut self.outline;
        if o.running.as_ref().is_none_or(|r| r.0 != m.key) {
            return;
        }
        (o.running, o.took) = (None, m.took);
        let Some(symbols) = m.symbols else { return };
        o.known.insert(
            m.key.id,
            Known {
                key: m.key,
                language: m.language,
                symbols: Arc::new(symbols),
            },
        );
        if self.ws.active_id() == Some(m.key.id)
            && let Some(old) = self.pick.take_if(|p| p.kind == PickKind::Symbols)
        {
            // Yazılan sorgu korunur.
            let mut new = self.symbol_pick();
            new.query = old.query;
            if !new.query.is_empty() {
                new.filter();
            }
            self.pick = Some(new);
        }
    }

    pub fn outline_of(&self, d: &Document) -> Status {
        if d.buffer.snapshot().len() > MAX_BYTES {
            return Status::TooLarge;
        }
        match self.outline.known.get(&d.id) {
            Some(k) if k.key.generation == d.generation => Status::Ready(k.symbols.clone()),
            _ => Status::Working,
        }
    }

    pub fn open_symbols(&mut self) {
        self.pick = Some(self.symbol_pick());
    }

    fn symbol_pick(&self) -> Pick {
        let mut items = vec![];
        if let Some((tab, d)) = self.ws.active()
            && let Status::Ready(symbols) = self.outline_of(d)
        {
            let line = d.buffer.snapshot().line_of(tab.view.primary().head);
            let current = at_line(&symbols, line);
            for (i, s) in symbols.iter().enumerate() {
                let action = PickAction::Symbol(s.range.clone(), s.line);
                let label = format!("{}{}", "    ".repeat(s.depth.min(8)), s.name);
                let mut item = Item::new(label, action).detail(crate::i18n::number(s.line + 1));
                item.current = current == Some(i);
                items.push(item);
            }
        }
        Pick::from_items(PickKind::Symbols, items)
    }

    pub fn go_to_symbol(&mut self, range: std::ops::Range<usize>, line: usize) {
        let p = &mut self.ws.panes[self.ws.focused];
        if let Some(t) = p.tabs.get_mut(p.active) {
            t.goto = Some(Goto::Range(range, line));
        }
        self.show_active();
    }
}
