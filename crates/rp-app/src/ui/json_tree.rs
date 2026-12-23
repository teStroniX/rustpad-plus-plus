//! JSON belgesinin ağaç görünümü: dallar açılıp kapanır, alanın yolu kopyalanır.
use super::find_bar::select_all;
use super::scroll;
use super::table::show_in_text;
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::documents::DocKey;
use crate::i18n::{Lang, T, fill, number};
use crate::jobs::{Jobs, Msg};
use crate::json::{self, Kind, NONE, Step, Tree};
use crate::theme;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, FontId, Frame, Id, Key, Label, Layout, Margin, Modifiers, Popup, Rect, RichText, Role, Sense,
    Shape, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use rp_search::{Cancel, Matcher, Query};
use rp_syntax::TokenKind;
use rp_text::Snapshot;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

/// Satırda gösterilen en uzun değer.
const MAX_VALUE: usize = 300;
/// Bu kadar düğümü olan belge bütünüyle açık başlar.
const SMALL: usize = 60;
/// Tek seferde açılan en çok düğüm.
const MAX_EXPAND: u32 = 200_000;
/// Belge değişince yeri aranan açık dallar.
const MAX_KEPT: usize = 5000;

pub struct Parsed {
    key: DocKey,
    snap: Snapshot,
    tree: Tree,
    too_large: bool,
}

/// Arka planda biten iş.
pub struct TreeMsg {
    id: u64,
    done: Option<Done>,
}

enum Done {
    Parsed(Arc<Parsed>),
    /// Aranan metin ve onu içeren düğümler.
    Found(String, Vec<u32>),
}

struct Task {
    id: u64,
    key: DocKey,
    find: Option<String>,
    cancel: Cancel,
}

/// Listedeki satır: düğüm, derinliği ve dizideki sırası.
#[derive(Clone, Copy)]
struct Line {
    node: u32,
    depth: u32,
    index: u32,
}

#[derive(Default)]
pub struct JsonTree {
    parsed: Option<Arc<Parsed>>,
    task: Option<Task>,
    open: HashSet<u32>,
    lines: Vec<Line>,
    /// `lines` açık dallarla uyuşmuyor.
    stale: bool,
    selected: Option<u32>,
    /// Seçili düğümün yolu.
    path: Option<(u32, String)>,
    reveal: bool,
    top: f64,
    pub find: String,
    found: Option<(String, Vec<u32>)>,
    pub focus_find: bool,
    pub copy: bool,
}

impl Drop for JsonTree {
    fn drop(&mut self) {
        if let Some(t) = &self.task {
            t.cancel.cancel();
        }
    }
}

fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Anahtarın kendisi; `:` ve boşluklar hariç.
fn key_text(s: &Snapshot, n: &json::Node) -> String {
    let raw = s.read(n.at as usize..n.value as usize);
    let end = memchr::memrchr(b'"', &raw).map_or(raw.len(), |e| e + 1);
    json::unescape(&raw[..end])
}

fn one_line(t: &str) -> String {
    let c = t.chars().take(MAX_VALUE);
    c.map(|c| if c.is_control() { ' ' } else { c }).collect()
}

impl JsonTree {
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.task.is_none() && self.parsed.is_some()
    }
    /// Seçili düğümün yolu.
    #[cfg(test)]
    pub fn selected_path(&self) -> Option<&str> {
        self.path.as_ref().map(|p| p.1.as_str())
    }
    /// Görünen satır sayısı.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    fn start(
        &mut self,
        find: Option<String>,
        key: DocKey,
        jobs: &Jobs,
        work: impl FnOnce(&Cancel) -> Done + Send + 'static,
    ) {
        if let Some(t) = &self.task {
            t.cancel.cancel();
        }
        let (id, cancel) = (next_id(), Cancel::default());
        self.task = Some(Task {
            id,
            key,
            find,
            cancel: cancel.clone(),
        });
        jobs.spawn(
            move |_| {
                let done = work(&cancel);
                let done = (!cancel.is_cancelled()).then_some(done);
                Msg::Tree(TreeMsg { id, done })
            },
            move || Msg::Tree(TreeMsg { id, done: None }),
        );
    }

    fn update(&mut self, jobs: &Jobs, key: DocKey, s: &Snapshot) {
        let Some(parsed) = self.parsed.clone().filter(|p| p.key == key) else {
            if !self
                .task
                .as_ref()
                .is_some_and(|t| t.find.is_none() && t.key == key)
            {
                let snap = s.clone();
                self.start(None, key, jobs, move |c| {
                    let too_large = snap.len() > json::MAX_BYTES;
                    let tree = if too_large {
                        Tree::default()
                    } else {
                        json::parse(&snap.read(0..snap.len()), c)
                    };
                    Done::Parsed(Arc::new(Parsed {
                        key,
                        snap,
                        tree,
                        too_large,
                    }))
                });
            }
            return;
        };
        if self.find.is_empty() {
            self.found = None;
            return;
        }
        let same = |f: &String| *f == self.find;
        let known = self.found.as_ref().is_some_and(|f| same(&f.0));
        if known
            || self
                .task
                .as_ref()
                .is_some_and(|t| t.find.as_ref().is_some_and(same))
        {
            return;
        }
        let text = self.find.clone();
        self.start(Some(text.clone()), key, jobs, move |c| {
            let query = Query {
                pattern: text.clone(),
                ..Default::default()
            };
            let mut found: Vec<u32> = vec![];
            if let Ok(m) = Matcher::new(&query) {
                let (s, nodes) = (&parsed.snap, &parsed.tree.nodes);
                let mut id = 0;
                m.for_each(s, 0..s.len(), c, &mut |r| {
                    id += nodes[id..].partition_point(|n| n.at as usize <= r.start).max(1) - 1;
                    if nodes.get(id).is_some_and(|n| r.start < n.end as usize)
                        && found.last() != Some(&(id as u32))
                    {
                        found.push(id as u32);
                    }
                    true
                });
            }
            Done::Found(text, found)
        });
    }

    fn finish(&mut self, done: Done) {
        self.task = None;
        match done {
            Done::Found(text, found) => {
                self.found = Some((text, found));
                // Yazarken ilk eşleşme gösterilir; seçili olan da uyuyorsa yerinde kalınır.
                let here = self.selected.unwrap_or(0);
                self.step_found(here, true);
            }
            Done::Parsed(p) => {
                let old = self.parsed.replace(p.clone());
                self.found = None;
                self.stale = true;
                self.path = None;
                let Some(old) = old.filter(|o| o.key.id == p.key.id && self.open.len() <= MAX_KEPT) else {
                    self.selected = None;
                    self.open.clear();
                    let all = p.tree.nodes.len() <= SMALL;
                    let ids = 0..p.tree.nodes.len() as u32;
                    self.open
                        .extend(ids.filter(|id| all || p.tree.nodes[*id as usize].parent == NONE));
                    return;
                };
                // Açık dallar ve seçim, yolları yeni ağaçta aranarak korunur.
                let map = Moved::new(&old, &p, self.open.iter().copied().chain(self.selected));
                self.open = self.open.iter().filter_map(|id| map.get(*id)).collect();
                self.selected = self.selected.and_then(|id| map.get(id));
            }
        }
    }

    fn select(&mut self, id: u32) {
        let Some(p) = &self.parsed else { return };
        for up in p.tree.ancestors(id) {
            self.stale |= self.open.insert(up);
        }
        self.selected = Some(id);
        self.reveal = true;
    }

    /// `from`dan sonraki (ya da önceki) eşleşme; `here` ise `from`un kendisi de olur.
    fn step_found(&mut self, from: u32, here: bool) {
        let Some((_, found)) = self.found.as_ref().filter(|f| !f.1.is_empty()) else {
            return;
        };
        let i = found.partition_point(|n| if here { *n < from } else { *n <= from });
        let id = found[i % found.len()];
        self.select(id);
    }
    fn step_back(&mut self, from: u32) {
        let Some((_, found)) = self.found.as_ref().filter(|f| !f.1.is_empty()) else {
            return;
        };
        let i = found.partition_point(|n| *n < from);
        let id = found[(i + found.len() - 1) % found.len()];
        self.select(id);
    }

    fn toggle(&mut self, id: u32) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.stale = true;
    }

    /// Dalın tamamını açar.
    fn expand(&mut self, id: u32) {
        if let Some(p) = &self.parsed {
            let to = p.tree.nodes[id as usize].next.min(id.saturating_add(MAX_EXPAND));
            let kinds = (id..to).filter(|i| p.tree.nodes[*i as usize].is_open_kind());
            self.open.extend(kinds);
            self.stale = true;
        }
    }

    fn rebuild(&mut self) {
        self.stale = false;
        self.lines.clear();
        let Some(p) = &self.parsed else { return };
        let tree = &p.tree;
        // Açık dalların sıradaki çocuğu: düğüm, bitiş, dizideki sıra.
        let mut stack = vec![(0, tree.nodes.len() as u32, 0)];
        while let Some((at, to, index)) = stack.pop() {
            if at >= to {
                continue;
            }
            let depth = stack.len() as u32;
            let n = &tree.nodes[at as usize];
            self.lines.push(Line {
                node: at,
                depth,
                index,
            });
            stack.push((n.next.max(at + 1), to, index + 1));
            if n.children > 0 && self.open.contains(&at) {
                stack.push((at + 1, n.next, 0));
            }
        }
    }

    fn row_of(&self, id: u32) -> Option<usize> {
        // Satırlar ön sıradadır.
        self.lines.binary_search_by_key(&id, |l| l.node).ok()
    }

    fn keys(&mut self, ui: &Ui, page: usize) {
        let Some(last) = self.lines.len().checked_sub(1) else {
            return;
        };
        let press = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let row = self.selected.and_then(|id| self.row_of(id));
        let now = row.unwrap_or(0);
        let to = [
            (Key::ArrowDown, row.map_or(0, |r| r + 1)),
            (Key::ArrowUp, now.saturating_sub(1)),
            (Key::PageDown, now + page),
            (Key::PageUp, now.saturating_sub(page)),
            (Key::Home, 0),
            (Key::End, last),
        ];
        for (key, to) in to {
            if press(key) {
                self.selected = Some(self.lines[to.min(last)].node);
                self.reveal = true;
                return;
            }
        }
        let (Some(id), Some(p)) = (self.selected, self.parsed.clone()) else {
            return;
        };
        let n = &p.tree.nodes[id as usize];
        let open = n.children > 0 && self.open.contains(&id);
        if press(Key::ArrowRight) {
            match (open, n.children) {
                (_, 0) => {}
                (true, _) => self.select(id + 1),
                _ => self.toggle(id),
            }
        } else if press(Key::ArrowLeft) {
            if open {
                self.toggle(id);
            } else if n.parent != NONE {
                self.select(n.parent);
            }
        } else if press(Key::Space) && n.children > 0 {
            self.toggle(id);
        }
    }

    fn value_of(&self, id: u32) -> Option<String> {
        let p = self.parsed.as_ref()?;
        let n = p.tree.nodes.get(id as usize)?;
        let raw = p.snap.read(n.range());
        Some(if n.kind == Kind::String {
            json::unescape(&raw)
        } else {
            String::from_utf8_lossy(&raw).into_owned()
        })
    }
}

/// Eski ağaçtaki düğümlerin yeni ağaçtaki karşılıkları.
struct Moved(std::collections::HashMap<u32, u32>);

impl Moved {
    fn new(old: &Parsed, new: &Parsed, ids: impl Iterator<Item = u32>) -> Self {
        let mut map = std::collections::HashMap::new();
        let mut ids: Vec<_> = ids.collect();
        ids.sort_unstable();
        ids.dedup();
        // Kapsayan önce gelir; çocuklar bir kez dolaşılıp aranan adımlar eşlenir.
        for id in ids {
            let chain: Vec<_> = std::iter::once(id).chain(old.tree.ancestors(id)).collect();
            for id in chain.into_iter().rev() {
                if map.contains_key(&id) {
                    continue;
                }
                let up = old.tree.nodes[id as usize].parent;
                let to = if up == NONE {
                    let i = old.tree.roots().position(|r| r == id);
                    i.and_then(|i| new.tree.roots().nth(i))
                } else {
                    map.get(&up)
                        .and_then(|to: &u32| same_child(old, new, up, id, *to))
                };
                match to {
                    Some(to) => map.insert(id, to),
                    None => break,
                };
            }
        }
        Self(map)
    }
    fn get(&self, id: u32) -> Option<u32> {
        self.0.get(&id).copied()
    }
}

fn same_child(old: &Parsed, new: &Parsed, up: u32, id: u32, to: u32) -> Option<u32> {
    let n = &old.tree.nodes[id as usize];
    if n.has_key() {
        let key = key_text(&old.snap, n);
        new.tree.children(to).find(|c| {
            let c = &new.tree.nodes[*c as usize];
            c.has_key() && key_text(&new.snap, c) == key
        })
    } else {
        let i = old.tree.children(up).position(|c| c == id)?;
        new.tree.children(to).nth(i)
    }
}

enum Act {
    /// Metinde göster; `true` ise metin kipine geçilir.
    Show(Range<usize>, bool),
    Copy(String),
}

impl App {
    pub fn on_tree(&mut self, m: TreeMsg) {
        let tabs = self.ws.panes.iter_mut().flat_map(|p| &mut p.tabs);
        for t in tabs.map(|t| &mut t.preview.tree) {
            // Çöken işin numarası kalır; aynı içerik yeniden denenmez.
            if t.task.as_ref().is_some_and(|x| x.id == m.id) {
                if let Some(d) = m.done {
                    t.finish(d);
                }
                return;
            }
        }
    }

    pub(super) fn json_tree(
        &mut self,
        ui: &mut Ui,
        pane: usize,
        size: f32,
        alone: bool,
        follow: Option<usize>,
    ) {
        let lang = self.lang;
        let tabs = self.ws.panes.get_mut(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        let Some(doc) = self.ws.docs.get(&tab.doc) else {
            return;
        };
        let (key, s) = (doc.key(), doc.buffer.snapshot());
        let t = &mut tab.preview.tree;
        if !doc.loading {
            t.update(&self.jobs, key, &s);
        }
        let fresh = t.parsed.clone().filter(|p| p.key == key);
        if let (Some(pos), Some(p)) = (follow.filter(|_| tab.preview.followed != follow), fresh) {
            tab.preview.followed = Some(pos);
            if let Some(id) = p.tree.node_at(pos) {
                t.select(id);
            }
        }
        if t.stale {
            t.rebuild();
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let input = Id::unique(("json_find", pane));
        let mut act = tree_bar(ui, t, input, lang);
        if t.stale {
            t.rebuild();
        }
        act = tree_rows(ui, t, pane, size, alone, lang).or(act);
        match act {
            None => {}
            Some(Act::Copy(text)) => ui.ctx().copy_text(text),
            Some(Act::Show(range, leave)) => {
                let line = s.line_of(range.start);
                show_in_text(tab, range, line, leave);
                self.focus_editor |= leave;
            }
        }
    }
}

/// Arama kutusu ve seçili alanın yolu.
fn tree_bar(ui: &mut Ui, t: &mut JsonTree, input: Id, lang: Lang) -> Option<Act> {
    let p = theme::of(ui);
    let mut act = None;
    let bar = Frame::new().fill(p.panel).inner_margin(Margin::symmetric(8, 5));
    bar.show(ui, |ui| {
        ui.horizontal(|ui| {
            let none = t.found.as_ref().is_some_and(|f| f.1.is_empty());
            let mut edit = TextEdit::singleline(&mut t.find)
                .id(input)
                .desired_width(200.0_f32.min(ui.available_width() * 0.4))
                .hint_text(lang.t(T::TreeFindHint));
            if none {
                edit = edit.text_color(p.error);
            }
            let r = ui.add(edit);
            if std::mem::take(&mut t.focus_find) {
                r.request_focus();
                select_all(ui, input, &t.find);
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                let from = t.selected.unwrap_or(0);
                if ui.input(|i| i.modifiers.shift) {
                    t.step_back(from);
                } else {
                    t.step_found(from, false);
                }
                r.request_focus();
            }
            if let Some((_, found)) = &t.found {
                let at = t.selected.and_then(|id| found.binary_search(&id).ok());
                let text = match at {
                    Some(i) => format!("{} / {}", number(i + 1), number(found.len())),
                    None => number(found.len()),
                };
                ui.label(RichText::new(text).color(p.weak));
            }
            if let (Some(id), Some(d)) = (t.selected, t.parsed.clone()) {
                if t.path.as_ref().is_none_or(|p| p.0 != id) {
                    let steps: Vec<Step> = d.tree.path(id, |r| d.snap.read(r));
                    t.path = Some((id, json::write_path(&steps)));
                }
                let path = t.path.as_ref().map_or("", |p| p.1.as_str());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Copy, lang.t(T::CopyFieldPath)).clicked() {
                        act = Some(Act::Copy(path.to_owned()));
                    }
                    let text = RichText::new(path).monospace().size(12.5).color(p.text);
                    ui.add(Label::new(text).truncate());
                });
            }
        });
    });
    let notice = t.parsed.as_ref().and_then(|d| {
        if d.too_large {
            return Some((lang.t(T::TreeTooLarge).to_owned(), None));
        }
        let at = d.tree.error?;
        let line = number(d.snap.line_of(at) + 1);
        Some((fill(lang.t(T::TreeBroken), &[&line]), Some(at)))
    });
    if let Some((text, at)) = notice {
        bar.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(p.warn, text);
                if let Some(at) = at
                    && ui.button(lang.t(T::ShowInText)).clicked()
                {
                    act = Some(Act::Show(at..at, true));
                }
            });
        });
    }
    act
}

fn tree_rows(ui: &mut Ui, t: &mut JsonTree, pane: usize, size: f32, alone: bool, lang: Lang) -> Option<Act> {
    let p = theme::of(ui);
    let all = ui.available_rect_before_wrap();
    ui.painter().rect_filled(all, 0.0, p.base);
    let Some(d) = t.parsed.clone() else {
        let at = egui::Align2::CENTER_CENTER;
        let font = FontId::proportional(14.0);
        ui.painter()
            .text(all.center(), at, lang.t(T::TreeWorking), font, p.weak);
        return None;
    };
    let font = FontId::monospace((size - 1.0).max(7.0));
    let row_h = (ui.fonts_mut(|f| f.row_height(&font)) + 6.0).round();
    let view = all.with_max_x(all.right() - scroll::BAR);
    let page = f64::from((view.height() / row_h).max(1.0));
    let focused = alone && ui.memory(|m| m.focused().is_none());
    if focused {
        t.keys(ui, (page as usize).saturating_sub(1).max(1));
        if t.stale {
            t.rebuild();
        }
    }
    if ui.rect_contains_pointer(all) {
        let y = ui.input(|i| {
            if i.modifiers.command {
                0.0
            } else {
                i.smooth_scroll_delta().y
            }
        });
        t.top -= f64::from(y / row_h);
    }
    if std::mem::take(&mut t.reveal)
        && let Some(row) = t.selected.and_then(|id| t.row_of(id))
    {
        let row = row as f64;
        if row < t.top || row + 1.0 > t.top + page {
            // Uzaktaki satır ortaya, komşusu kenara gelir.
            let far = row + 1.0 < t.top || row > t.top + page;
            let up = if far { page / 2.0 } else { page - 1.0 };
            t.top = if row < t.top && !far { row } else { row - up };
        }
    }
    let id = ui.scope_id().with(("json", pane));
    let track = Rect::from_min_max(pos2(view.right(), all.top()), all.max);
    scroll::bar(
        ui,
        id.with("y"),
        track,
        true,
        &mut t.top,
        page,
        t.lines.len() as f64 + 0.5,
    );

    let colors = &theme::current(ui).editor;
    let first = t.top.floor() as usize;
    let mut y = all.top() - ((t.top - first as f64) as f32 * row_h).round();
    let mut act = None;
    let mut toggled = None;
    let mut expand = None;
    let clip = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
    for at in first..t.lines.len() {
        if y >= all.bottom() {
            break;
        }
        let Line { node, depth, index } = t.lines[at];
        let n = &d.tree.nodes[node as usize];
        let rect = Rect::from_min_size(pos2(view.left(), y), vec2(view.width(), row_h));
        y += row_h;
        let name = if n.has_key() {
            one_line(&key_text(&d.snap, n))
        } else if n.parent != NONE {
            index.to_string()
        } else {
            String::new()
        };
        let open = t.open.contains(&node);
        let (value, kind) = match n.kind {
            Kind::Object => (
                format!("{{{}}}", number(n.children as usize)),
                TokenKind::Punctuation,
            ),
            Kind::Array => (
                format!("[{}]", number(n.children as usize)),
                TokenKind::Punctuation,
            ),
            k => {
                let r = n.range();
                let raw = d.snap.read(r.start..r.end.min(r.start + 4 * MAX_VALUE));
                let kind = match k {
                    Kind::String => TokenKind::String,
                    Kind::Number => TokenKind::Number,
                    _ => TokenKind::Constant,
                };
                (one_line(&String::from_utf8_lossy(&raw)), kind)
            }
        };
        let r = ui.interact(rect.intersect(view), id.with(at - first), Sense::click());
        let label = if name.is_empty() {
            value.clone()
        } else {
            format!("{name}: {value}")
        };
        r.widget_info(|| WidgetInfo::selected(Role::ListItem, true, t.selected == Some(node), &label));
        if t.selected == Some(node) {
            clip.rect_filled(rect, 0.0, p.pressed);
        } else if r.hovered() {
            clip.rect_filled(rect, 0.0, p.hover);
        }
        // Çok derin dallarda girinti ekranın yarısını geçmez.
        let x = rect.left() + 8.0 + (depth as f32 * 16.0).min(view.width() * 0.5);
        if n.children > 0 {
            let c = pos2(x + 5.0, rect.center().y);
            let tri = if open {
                vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
            } else {
                vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
            };
            clip.add(Shape::convex_polygon(tri, p.weak, Stroke::NONE));
        }
        let mut job = LayoutJob::default();
        if !name.is_empty() {
            let color = if n.has_key() {
                colors.token(TokenKind::Property)
            } else {
                p.weak
            };
            job.append(&name, 0.0, TextFormat::simple(font.clone(), color));
            job.append(":  ", 0.0, TextFormat::simple(font.clone(), p.weak));
        }
        let color = if n.is_open_kind() {
            p.weak
        } else {
            colors.token(kind)
        };
        job.append(&value, 0.0, TextFormat::simple(font.clone(), color));
        job.wrap = TextWrapping::truncate_at_width((view.right() - x - 24.0).max(20.0));
        let g = ui.painter().layout_job(job);
        clip.galley(pos2(x + 16.0, rect.center().y - g.size().y / 2.0), g, p.text);
        if r.clicked() || r.secondary_clicked() {
            t.selected = Some(node);
            ui.memory_mut(|m| m.stop_text_input());
        }
        if r.clicked() {
            let arrow = r.interact_pointer_pos().is_some_and(|m| m.x < x + 14.0);
            if arrow && n.children > 0 {
                toggled = Some(node);
            } else if !alone {
                act = Some(Act::Show(n.range(), false));
            }
        }
        if r.double_clicked() && !r.interact_pointer_pos().is_some_and(|m| m.x < x + 14.0) {
            if n.children > 0 {
                toggled = Some(node);
            } else {
                act = Some(Act::Show(n.range(), true));
            }
        }
        Popup::context_menu(&r).style(theme::menu_style).show(|ui| {
            let mut item = |text: T| {
                let hit = ui.button(lang.t(text)).clicked();
                if hit {
                    ui.close();
                }
                hit
            };
            if item(T::CopyFieldPath) {
                let steps = d.tree.path(node, |r| d.snap.read(r));
                act = Some(Act::Copy(json::write_path(&steps)));
            }
            if item(T::CopyValue) {
                act = t.value_of(node).map(Act::Copy);
            }
            if item(T::ShowInText) {
                act = Some(Act::Show(n.range(), true));
            }
            if n.children > 0 && item(T::ExpandAll) {
                expand = Some(node);
            }
        });
    }
    if let Some(id) = toggled {
        t.toggle(id);
    }
    if let Some(id) = expand {
        t.expand(id);
    }
    if toggled.is_some() || expand.is_some() {
        ui.ctx().request_repaint();
    }
    if let Some(id) = t.selected {
        let copy = std::mem::take(&mut t.copy)
            || focused && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy {
            act = t.value_of(id).map(Act::Copy);
        }
        if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            act = Some(Act::Show(d.tree.nodes[id as usize].range(), true));
        }
    }
    act
}
