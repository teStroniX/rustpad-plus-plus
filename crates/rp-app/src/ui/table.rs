//! CSV belgesinin tablo görünümü: sabit başlık, sıralama, süzme ve sütun genişliği.
use super::find_bar::select_all;
use super::scroll;
use super::widgets::{self, toggle};
use crate::app::App;
use crate::csv::{self, Sort};
use crate::documents::{DocKey, Goto, Tab};
use crate::i18n::{Lang, T, fill, number};
use crate::jobs::{Jobs, Msg};
use crate::theme;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Button, FontId, Frame, Id, Key, Label, Layout, Margin, Modifiers, Popup, Pos2, Rect, RichText,
    Role, Sense, Shape, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use rp_search::{Cancel, Matcher, Query};
use rp_text::Snapshot;
use std::ops::Range;
use std::sync::Arc;

/// Hücrenin iki yanındaki boşluk.
const PAD: f32 = 8.0;
const MIN_WIDTH: f32 = 36.0;
const MAX_WIDTH: f32 = 380.0;
/// Sütun sayısı, genişliği ve türü için bakılan kayıtlar.
const SAMPLE: usize = 300;
/// Bir hücrenin çizilen en uzun metni.
const MAX_CELL: usize = 400;
/// Çizilen en çok sütun; daha genişi metin olarak okunmalıdır.
const MAX_COLUMNS: usize = 2000;

/// Belgenin bir sürümündeki kayıtlar.
pub struct Index {
    key: DocKey,
    snap: Snapshot,
    delim: u8,
    /// Ayırıcıyı kullanıcı seçti.
    asked: Option<u8>,
    starts: Vec<usize>,
    columns: Vec<Column>,
    /// İlk satır başlığa benziyor: hiçbir alanı boş ya da sayı değil.
    titled: bool,
}

struct Column {
    /// En uzun değerin harf sayısı.
    chars: usize,
    numeric: bool,
}

/// Arka planda biten iş.
pub struct TableMsg {
    id: u64,
    done: Option<Done>,
}

enum Done {
    Index(Arc<Index>),
    Rows(View, Arc<Vec<u32>>),
}

/// Satırları belirleyen seçimler.
#[derive(Clone, Debug, Default, PartialEq)]
struct View {
    filter: String,
    /// Süzülen sütun; yoksa hepsi.
    column: Option<usize>,
    sort: Option<Sort>,
    header: bool,
}

struct Task {
    id: u64,
    key: DocKey,
    asked: Option<u8>,
    view: Option<View>,
    cancel: Cancel,
}

#[derive(Default)]
pub struct Table {
    index: Option<Arc<Index>>,
    /// Gösterilen kayıtlar ve hangi seçimle bulundukları.
    rows: Option<(View, Arc<Vec<u32>>)>,
    task: Option<Task>,
    want: View,
    delim: Option<u8>,
    /// Kullanıcının başlık seçimi.
    header: Option<bool>,
    widths: Vec<f32>,
    /// İlk görünen satır ve sola kaydırma.
    top: f64,
    left: f64,
    /// Seçili satırın listedeki sırası ve sütunu.
    pub cell: (usize, usize),
    /// Seçili hücre görünür yapılsın.
    reveal: bool,
    pub focus_filter: bool,
    pub copy: bool,
}

impl Drop for Table {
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

impl Index {
    fn new(key: DocKey, snap: Snapshot, asked: Option<u8>, cancel: &Cancel) -> Self {
        let delim = asked.unwrap_or_else(|| csv::detect(&snap));
        let starts = csv::index(&snap, delim, cancel);
        let mut columns: Vec<Column> = vec![];
        let mut titled = false;
        for row in 0..starts.len().min(SAMPLE) {
            let (_, rec) = csv::record(&snap, &starts, row);
            let fields = csv::split(&rec, delim);
            if row == 0 {
                titled = fields.iter().all(|f| {
                    let v = csv::value(&rec[f.clone()]);
                    !v.trim().is_empty() && csv::number(&v).is_none()
                });
            }
            for (i, f) in fields.into_iter().enumerate().take(MAX_COLUMNS) {
                let v = csv::value(&rec[f]);
                if i == columns.len() {
                    columns.push(Column {
                        chars: 0,
                        numeric: true,
                    });
                }
                let c = &mut columns[i];
                c.chars = c.chars.max(v.chars().take(MAX_CELL).count());
                // Başlık sayısal sütunu bozmaz.
                c.numeric &= row == 0 || v.trim().is_empty() || csv::number(&v).is_some();
            }
        }
        Self {
            key,
            snap,
            delim,
            asked,
            starts,
            columns,
            titled,
        }
    }

    /// Kaydın belgedeki yeri ve alanları.
    fn record(&self, row: usize) -> (usize, Vec<u8>, Vec<Range<usize>>) {
        let (at, rec) = csv::record(&self.snap, &self.starts, row);
        let fields = csv::split(&rec, self.delim);
        (at, rec, fields)
    }
}

/// Tek satırda gösterilecek metin.
fn shown(v: &str) -> String {
    let short = v.chars().take(MAX_CELL);
    short.map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn delimiter_name(d: u8, lang: Lang) -> String {
    match d {
        b',' => format!("{}  ,", lang.t(T::DelimComma)),
        b';' => format!("{}  ;", lang.t(T::DelimSemicolon)),
        b'\t' => lang.t(T::DelimTab).to_owned(),
        _ => format!("{}  |", lang.t(T::DelimPipe)),
    }
}

impl Table {
    fn header(&self) -> bool {
        self.header
            .unwrap_or_else(|| self.index.as_ref().is_some_and(|i| i.titled))
    }
    /// Listede kaç satır var.
    pub fn len(&self) -> usize {
        self.rows.as_ref().map_or(0, |r| r.1.len())
    }
    /// Aranan sürüm ve seçimler gösteriliyor.
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.task.is_none() && self.rows.is_some()
    }

    fn start(
        &mut self,
        view: Option<View>,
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
            asked: self.delim,
            view,
            cancel: cancel.clone(),
        });
        jobs.spawn(
            move |_| {
                let done = work(&cancel);
                let done = (!cancel.is_cancelled()).then_some(done);
                Msg::Table(TableMsg { id, done })
            },
            move || Msg::Table(TableMsg { id, done: None }),
        );
    }

    /// Belge ya da seçimler değiştiyse gereken işi başlatır; o sürede eski tablo görünür.
    fn update(&mut self, jobs: &Jobs, key: DocKey, s: &Snapshot) {
        let fresh = |i: &Arc<Index>| i.key == key && i.asked == self.delim;
        if !self.index.as_ref().is_some_and(fresh) {
            let running = |t: &Task| t.view.is_none() && t.key == key && t.asked == self.delim;
            if !self.task.as_ref().is_some_and(running) {
                let (s, asked) = (s.clone(), self.delim);
                self.start(None, key, jobs, move |c| {
                    Done::Index(Arc::new(Index::new(key, s, asked, c)))
                });
            }
            return;
        }
        self.want.header = self.header();
        let same = |v: &View| *v == self.want;
        if self.rows.as_ref().is_some_and(|r| same(&r.0)) {
            return;
        }
        if self
            .task
            .as_ref()
            .is_some_and(|t| t.view.as_ref().is_some_and(same))
        {
            return;
        }
        let (Some(index), v) = (self.index.clone(), self.want.clone()) else {
            return;
        };
        self.start(Some(v.clone()), key, jobs, move |c| {
            let query = Query {
                pattern: v.filter.clone(),
                ..Default::default()
            };
            let m = (!v.filter.is_empty())
                .then(|| Matcher::new(&query).ok())
                .flatten();
            let (i, first) = (&index, usize::from(v.header));
            let filter = m.as_ref().map(|m| (m, v.column));
            let rows = csv::arrange(&i.snap, &i.starts, i.delim, first, filter, v.sort, c);
            Done::Rows(v, Arc::new(rows))
        });
    }

    fn finish(&mut self, done: Done) {
        self.task = None;
        match done {
            Done::Index(i) => {
                let same = self.index.as_ref().is_some_and(|o| {
                    o.columns.len() == i.columns.len() && o.delim == i.delim && o.key.id == i.key.id
                });
                if !same {
                    // Sütunlar değişti: elle verilen genişlikler ve seçimler artık bir şey anlatmaz.
                    self.widths.clear();
                    (self.want.sort, self.want.column) = (None, None);
                }
                self.index = Some(i);
                self.rows = None;
            }
            Done::Rows(v, rows) => {
                // Süzülen ya da sıralanan liste baştan gösterilir.
                if self.rows.as_ref().is_some_and(|r| r.0 != v) {
                    (self.top, self.cell.0) = (0.0, 0);
                }
                self.cell.0 = self.cell.0.min(rows.len().saturating_sub(1));
                self.rows = Some((v, rows));
            }
        }
    }

    /// Belgedeki konumun kaydını seçer.
    fn select_at(&mut self, pos: usize) {
        if let (Some(i), Some((v, rows))) = (&self.index, &self.rows)
            && v.sort.is_none()
        {
            let row = i.starts.partition_point(|s| *s <= pos).saturating_sub(1) as u32;
            self.cell.0 = rows
                .partition_point(|r| *r < row)
                .min(rows.len().saturating_sub(1));
            self.reveal = true;
        }
    }

    /// Listedeki satırın hücre metni ve belgedeki aralığı.
    pub fn text_of(&self, row: usize, column: Option<usize>) -> Option<(String, Range<usize>)> {
        let index = self.index.as_ref()?;
        let id = *self.rows.as_ref()?.1.get(row)? as usize;
        let (at, rec, fields) = index.record(id);
        Some(match column {
            None => (String::from_utf8_lossy(&rec).into_owned(), at..at + rec.len()),
            Some(c) => {
                let f = fields.get(c)?.clone();
                let text = csv::value(&rec[f.clone()]).into_owned();
                (text, at + f.start..at + f.end)
            }
        })
    }

    fn keys(&mut self, ui: &Ui, page: usize) {
        let press = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        let (rows, columns) = (self.len(), self.widths.len());
        if rows == 0 {
            return;
        }
        let (row, col) = self.cell;
        let (none, ctrl) = (Modifiers::NONE, Modifiers::COMMAND);
        let to =
            |m, k, r: usize, c: usize| press(m, k).then_some((r.min(rows - 1), c.min(columns.max(1) - 1)));
        let moved = to(ctrl, Key::Home, 0, 0)
            .or_else(|| to(ctrl, Key::End, rows, columns))
            .or_else(|| to(none, Key::ArrowDown, row + 1, col))
            .or_else(|| to(none, Key::ArrowUp, row.saturating_sub(1), col))
            .or_else(|| to(none, Key::ArrowRight, row, col + 1))
            .or_else(|| to(none, Key::ArrowLeft, row, col.saturating_sub(1)))
            .or_else(|| to(none, Key::PageDown, row + page, col))
            .or_else(|| to(none, Key::PageUp, row.saturating_sub(page), col))
            .or_else(|| to(none, Key::Home, row, 0))
            .or_else(|| to(none, Key::End, row, columns));
        if let Some(c) = moved {
            (self.cell, self.reveal) = (c, true);
        }
    }
}

/// Tablodan istenen iş.
enum Act {
    /// Metinde göster; `true` ise metin kipine geçilir.
    Show(usize, usize, bool),
    Copy(String),
}

impl App {
    pub fn on_table(&mut self, m: TableMsg) {
        let tabs = self.ws.panes.iter_mut().flat_map(|p| &mut p.tabs);
        for t in tabs.map(|t| &mut t.preview.table) {
            // Çöken işin numarası kalır; aynı içerik yeniden denenmez.
            if t.task.as_ref().is_some_and(|x| x.id == m.id) {
                if let Some(d) = m.done {
                    t.finish(d);
                }
                return;
            }
        }
    }

    pub(super) fn table(&mut self, ui: &mut Ui, pane: usize, size: f32, alone: bool, follow: Option<usize>) {
        let lang = self.lang;
        let tabs = self.ws.panes.get_mut(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        let Some(doc) = self.ws.docs.get(&tab.doc) else {
            return;
        };
        let (key, s) = (doc.key(), doc.buffer.snapshot());
        let input = Id::unique(("table_filter", pane));
        let t = &mut tab.preview.table;
        if !doc.loading {
            t.update(&self.jobs, key, &s);
        }
        if let Some(pos) = follow.filter(|_| t.rows.is_some() && tab.preview.followed != follow) {
            tab.preview.followed = Some(pos);
            t.select_at(pos);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        table_bar(ui, t, input, lang);
        let act = grid(ui, t, pane, size, alone, lang);
        self.table_act(ui, pane, act);
    }

    fn table_act(&mut self, ui: &Ui, pane: usize, act: Option<Act>) {
        let tabs = self.ws.panes.get_mut(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        match act {
            None => {}
            Some(Act::Copy(text)) => ui.ctx().copy_text(text),
            Some(Act::Show(row, column, leave)) => {
                let t = &tab.preview.table;
                let found = t.text_of(row, Some(column)).or_else(|| t.text_of(row, None));
                if let (Some((_, range)), Some(i)) = (found, &t.index) {
                    let line = i.snap.line_of(range.start);
                    show_in_text(tab, range, line, leave);
                    if leave {
                        self.focus_editor = true;
                    }
                }
            }
        }
    }
}

/// Aralığı metinde seçer; `leave` değilse kip değişmez.
pub(super) fn show_in_text(tab: &mut Tab, range: Range<usize>, line: usize, leave: bool) {
    if leave {
        tab.preview.mode = super::preview::Mode::Edit;
    }
    // Yan yana kipte tablonun kendisi yerinden oynamasın.
    tab.preview.quiet = !leave;
    tab.goto = Some(Goto::Range(range, line));
}

fn table_bar(ui: &mut Ui, t: &mut Table, input: Id, lang: Lang) {
    let p = theme::of(ui);
    Frame::new()
        .fill(p.panel)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let width = 240.0_f32.min(ui.available_width() * 0.4);
                let r = ui.add(
                    TextEdit::singleline(&mut t.want.filter)
                        .id(input)
                        .desired_width(width)
                        .hint_text(lang.t(T::TableFilterHint)),
                );
                if std::mem::take(&mut t.focus_filter) {
                    r.request_focus();
                    select_all(ui, input, &t.want.filter);
                }
                let titles = titles(t);
                let name = |c: Option<usize>| match c {
                    None => lang.t(T::AllColumns).to_owned(),
                    Some(c) => titles.get(c).cloned().unwrap_or_default(),
                };
                let cut = |s: String| {
                    if s.chars().count() > 20 {
                        format!("{}…", s.chars().take(19).collect::<String>())
                    } else {
                        s
                    }
                };
                let b = drop_button(ui, &cut(name(t.want.column)));
                Popup::menu(&b).style(theme::menu_style).show(|ui| {
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        for c in std::iter::once(None).chain((0..titles.len()).map(Some)) {
                            let mark = if t.want.column == c { "✓  " } else { "      " };
                            if ui.button(format!("{mark}{}", cut(name(c)))).clicked() {
                                t.want.column = c;
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(now) = t.index.as_ref().map(|i| i.delim) {
                    let b = drop_button(ui, &delimiter_name(now, lang));
                    let b = b.on_hover_text(lang.t(T::Delimiter));
                    Popup::menu(&b).style(theme::menu_style).show(|ui| {
                        for d in csv::DELIMITERS {
                            let mark = if d == now { "✓  " } else { "      " };
                            if ui.button(format!("{mark}{}", delimiter_name(d, lang))).clicked() {
                                t.delim = Some(d);
                                ui.close();
                            }
                        }
                    });
                }
                let mut header = t.header();
                if toggle(ui, &mut header, lang.t(T::HeaderRow), lang.t(T::HeaderRowHint)).changed() {
                    t.header = Some(header);
                }
                let total = t
                    .index
                    .as_ref()
                    .map_or(0, |i| i.starts.len().saturating_sub(usize::from(t.header())));
                let text = match &t.rows {
                    _ if t.task.is_some() => lang.t(T::TableWorking).to_owned(),
                    Some((v, rows)) if !v.filter.is_empty() => {
                        fill(lang.t(T::FilterCount), &[&number(rows.len()), &number(total)])
                    }
                    Some((_, rows)) => fill(
                        lang.t(T::TableCount),
                        &[&number(rows.len()), &number(titles.len())],
                    ),
                    None => String::new(),
                };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(text).color(p.weak)).truncate());
                });
            });
        });
}

/// Sütun adları; başlık satırı yoksa sıra numaraları.
fn titles(t: &Table) -> Vec<String> {
    let Some(i) = &t.index else { return vec![] };
    let first = t.header().then(|| i.record(0));
    (0..i.columns.len())
        .map(|c| {
            let text = first.as_ref().and_then(|(_, rec, f)| {
                let v = shown(&csv::value(&rec[f.get(c)?.clone()]));
                (!v.trim().is_empty()).then_some(v)
            });
            text.unwrap_or_else(|| (c + 1).to_string())
        })
        .collect()
}

fn grid(ui: &mut Ui, t: &mut Table, pane: usize, size: f32, alone: bool, lang: Lang) -> Option<Act> {
    let p = theme::of(ui);
    let all = ui.available_rect_before_wrap();
    ui.painter().rect_filled(all, 0.0, p.base);
    let (Some(index), Some((_, rows))) = (t.index.clone(), t.rows.clone()) else {
        if t.index.is_none() {
            let font = FontId::proportional(14.0);
            let at = egui::Align2::CENTER_CENTER;
            ui.painter()
                .text(all.center(), at, lang.t(T::TableWorking), font, p.weak);
        }
        return None;
    };
    let font = FontId::monospace((size - 1.0).max(7.0));
    let (glyph, high) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
    let row_h = (high + 7.0).round();
    let titles = titles(t);
    if t.widths.len() != titles.len() {
        let wide = |(c, title): (&Column, &String)| {
            // Başlıkta sıralama oku için de yer kalır.
            let chars = c.chars.max(title.chars().count() + 2);
            (chars as f32 * glyph + 2.0 * PAD + 2.0)
                .clamp(MIN_WIDTH, MAX_WIDTH)
                .round()
        };
        t.widths = index.columns.iter().zip(&titles).map(wide).collect();
    }
    let digits = number(index.snap.line_count()).chars().count().max(2);
    let gutter = (digits as f32 * glyph + 2.0 * PAD).round();
    let head = Rect::from_min_max(all.min, pos2(all.right(), all.top() + row_h + 3.0));
    let body = Rect::from_min_max(pos2(all.left(), head.bottom()), all.max);
    let view = Rect::from_min_max(
        pos2(body.left() + gutter, body.top()),
        body.max - vec2(scroll::BAR, scroll::BAR),
    );
    let page = f64::from((view.height() / row_h).max(1.0));
    let total_w: f32 = t.widths.iter().sum();
    let focused = alone && ui.memory(|m| m.focused().is_none());
    if focused {
        t.keys(ui, (page as usize).saturating_sub(1).max(1));
    }
    if ui.rect_contains_pointer(all) {
        let d = ui.input_mut(|i| {
            let d = i.smooth_scroll_delta();
            let plain = !i.modifiers.command;
            if plain { d } else { egui::Vec2::ZERO }
        });
        t.top -= f64::from(d.y / row_h);
        t.left -= f64::from(d.x);
    }
    if std::mem::take(&mut t.reveal) {
        let (row, col) = (t.cell.0 as f64, t.cell.1.min(t.widths.len()));
        t.top = t.top.clamp((row + 1.0 - page).max(0.0), row.max(0.0));
        let x = f64::from(t.widths[..col].iter().sum::<f32>());
        let w = f64::from(t.widths.get(col).copied().unwrap_or(0.0));
        t.left = t.left.min(x).max((x + w - f64::from(view.width())).min(x));
    }
    let id = ui.scope_id().with(("table", pane));
    let bar_y = Rect::from_min_max(pos2(view.right(), body.top()), pos2(all.right(), view.bottom()));
    let bar_x = Rect::from_min_max(pos2(view.left(), view.bottom()), pos2(view.right(), all.bottom()));
    // Son satırdan sonra yarım satırlık boşluk kalır.
    scroll::bar(
        ui,
        id.with("y"),
        bar_y,
        true,
        &mut t.top,
        page,
        rows.len() as f64 + 0.5,
    );
    let (vw, tw) = (f64::from(view.width()), f64::from(total_w));
    scroll::bar(ui, id.with("x"), bar_x, false, &mut t.left, vw, tw);

    // Görünen sütunlar.
    let mut spans = vec![];
    let mut x = view.left() - t.left as f32;
    for (c, w) in t.widths.iter().enumerate() {
        if x + w > view.left() && x < view.right() {
            spans.push((c, x, *w));
        }
        x += w;
    }
    let mut act = None;
    let text = |ui: &Ui, clip: Rect, at: Pos2, w: f32, s: String, right: bool, color| {
        let mut job = LayoutJob::simple_singleline(s, font.clone(), color);
        job.wrap = TextWrapping::truncate_at_width((w - 2.0 * PAD).max(1.0));
        let g = ui.painter().layout_job(job);
        let dx = if right { w - PAD - g.size().x } else { PAD };
        let at = pos2(at.x + dx, at.y + (row_h - g.size().y) / 2.0);
        ui.painter()
            .with_clip_rect(clip.intersect(ui.clip_rect()))
            .galley(at, g, color);
    };
    let cells = Rect::from_min_max(view.min, pos2(view.right(), view.bottom()));
    let first = t.top.floor() as usize;
    let mut y = body.top() - ((t.top - first as f64) as f32 * row_h).round();
    let clip = body.with_max_y(view.bottom());
    for at in first..rows.len() {
        if y >= view.bottom() {
            break;
        }
        let (start, rec, fields) = index.record(rows[at] as usize);
        let line = if index.snap.index_ready() {
            index.snap.line_of(start) + 1
        } else {
            rows[at] as usize + 1
        };
        let strip = Rect::from_min_size(pos2(body.left(), y), vec2(view.right() - body.left(), row_h));
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        if at == t.cell.0 {
            painter.rect_filled(strip, 0.0, p.hover);
        }
        painter.hline(
            strip.x_range(),
            strip.bottom() - 0.5,
            Stroke::new(1.0, p.border.gamma_multiply(0.6)),
        );
        let gutter_rect = Rect::from_min_size(strip.min, vec2(gutter, row_h));
        text(ui, clip, gutter_rect.min, gutter, number(line), true, p.weak);
        for &(c, x, w) in &spans {
            let rect = Rect::from_min_size(pos2(x, y), vec2(w, row_h));
            let seen = rect.intersect(cells);
            let value = fields.get(c).map(|f| csv::value(&rec[f.clone()]));
            let label = value.as_deref().map(shown).unwrap_or_default();
            let r = ui.interact(seen, id.with((at - first, c)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Cell, true, t.cell == (at, c), &label));
            if t.cell == (at, c) {
                let line = Stroke::new(1.0, p.accent);
                let g = ui.painter().with_clip_rect(cells.intersect(ui.clip_rect()));
                g.rect_stroke(
                    rect.with_max_x(rect.right() - 1.0).shrink(0.5),
                    0.0,
                    line,
                    egui::StrokeKind::Inside,
                );
            }
            if r.clicked() || r.secondary_clicked() {
                t.cell = (at, c);
                ui.memory_mut(|m| m.stop_text_input());
                act = act.or((!alone && r.clicked()).then_some(Act::Show(at, c, false)));
            }
            if r.double_clicked() {
                act = Some(Act::Show(at, c, true));
            }
            let right = index.columns[c].numeric;
            // Sığmayan ya da satır sonu içeren değer üstüne gelince bütünüyle görünür.
            let cut = value
                .as_deref()
                .is_some_and(|v| v.contains('\n') || v.chars().count() as f32 * glyph > w - 2.0 * PAD);
            let r = if cut {
                let full: String = value.iter().flat_map(|v| v.chars()).take(3000).collect();
                r.on_hover_text(full)
            } else {
                r
            };
            text(ui, cells, rect.min, w, label, right, p.text);
            Popup::context_menu(&r).style(theme::menu_style).show(|ui| {
                let copy = |column| t.text_of(at, column).map(|x| Act::Copy(x.0));
                if ui.button(lang.t(T::CopyCell)).clicked() {
                    act = copy(Some(c));
                    ui.close();
                }
                if ui.button(lang.t(T::CopyRow)).clicked() {
                    act = copy(None);
                    ui.close();
                }
                if ui.button(lang.t(T::ShowInText)).clicked() {
                    act = Some(Act::Show(at, c, true));
                    ui.close();
                }
            });
        }
        y += row_h;
    }

    // Başlık.
    let g = ui.painter().with_clip_rect(head.intersect(ui.clip_rect()));
    g.rect_filled(head, 0.0, p.panel);
    g.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.border));
    let heads = Rect::from_min_max(pos2(view.left(), head.top()), pos2(view.right(), head.bottom()));
    let lines = Rect::from_min_max(heads.min, pos2(view.right(), view.bottom()));
    for &(c, x, w) in &spans {
        let rect = Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
        let r = ui.interact(rect.intersect(heads), id.with(("head", c)), Sense::click());
        let sort = t.want.sort.filter(|s| s.column == c);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, sort.is_some(), &titles[c]));
        if r.hovered() {
            ui.painter().rect_filled(rect.intersect(heads), 0.0, p.hover);
        }
        if r.clicked() {
            // Artan, azalan, belgedeki sıra.
            t.want.sort = match sort {
                None => Some(Sort {
                    column: c,
                    down: false,
                }),
                Some(s) if !s.down => Some(Sort {
                    column: c,
                    down: true,
                }),
                _ => None,
            };
        }
        let r = r.on_hover_text(lang.t(T::SortHint));
        let room = if sort.is_some() { w - 12.0 } else { w };
        let color = if sort.is_some() { p.accent } else { p.text };
        let right = index.columns[c].numeric;
        text(
            ui,
            heads,
            rect.min + vec2(0.0, 1.0),
            room,
            titles[c].clone(),
            right,
            color,
        );
        if let Some(s) = sort {
            let (m, h) = (
                pos2(rect.right() - 12.0, rect.center().y),
                if s.down { 3.0 } else { -3.0 },
            );
            let tri = vec![m + vec2(-4.0, -h), m + vec2(4.0, -h), m + vec2(0.0, h)];
            let g = ui.painter().with_clip_rect(heads.intersect(ui.clip_rect()));
            g.add(Shape::convex_polygon(tri, p.accent, Stroke::NONE));
        }
        drop(r);
        let edge = x + w - 0.5;
        if lines.x_range().contains(edge) {
            ui.painter()
                .vline(edge, lines.y_range(), Stroke::new(1.0, p.border));
        }
        // Kenar başlıktan sonra gelir ki tutulunca sıralama değişmesin.
        let grip = Rect::from_center_size(pos2(edge, head.center().y), vec2(9.0, head.height()));
        let r = ui.interact(grip.intersect(heads), id.with(("grip", c)), Sense::drag());
        let r = r.on_hover_and_drag_cursor(egui::CursorIcon::ResizeColumn);
        if r.dragged() {
            t.widths[c] = (w + r.drag_delta().x).max(MIN_WIDTH);
        }
    }
    let edge = view.left() - 0.5;
    ui.painter()
        .vline(edge, all.top()..=view.bottom(), Stroke::new(1.0, p.border));
    if rows.is_empty() {
        let at = egui::Align2::CENTER_CENTER;
        ui.painter().text(
            view.center(),
            at,
            lang.t(T::NoMatches),
            FontId::proportional(14.0),
            p.weak,
        );
    }
    let copy = std::mem::take(&mut t.copy)
        || focused && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    if copy {
        act = t.text_of(t.cell.0, Some(t.cell.1)).map(|x| Act::Copy(x.0));
    }
    if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && !rows.is_empty() {
        act = Some(Act::Show(t.cell.0, t.cell.1, true));
    }
    act
}

/// Menü açan düğme. Ok çizilir, çünkü bu işaret her sistemin yazı tipinde yoktur.
fn drop_button(ui: &mut Ui, text: &str) -> egui::Response {
    let b = ui.add(Button::new(format!("{text}      ")));
    let at = egui::pos2(b.rect.right() - 13.0, b.rect.center().y);
    let color = ui.style().interact(&b).text_color();
    widgets::paint(ui, widgets::Icon::Down, at, 12.0, color);
    b
}
