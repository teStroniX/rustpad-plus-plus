//! Markdown önizlemesi: blokların çizimi, kaydırma ve bağlantılar.
use super::tools::{self, Tool};
use super::widgets::paint_check;
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::documents::{DocId, DocKey, IfMissing};
use crate::i18n::{Lang, T};
use crate::markdown::{self, Block, Inline, Note, Run, Style, Top, percent_decode, slug, text_of};
use crate::theme::{self, Palette, Theme};
use egui::text::{LayoutJob, TextFormat};
use egui::text_selection::LabelSelectionState;
use egui::{
    Align, Color32, FontFamily, FontId, Id, Key, Label, Margin, Modifiers, Rect, Role, ScrollArea, Sense,
    Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use pulldown_cmark::Alignment;
use rp_editor::Command;
use rp_syntax::{Highlighter, Span};
use rp_text::{Buffer, Snapshot};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Daha büyük belge önizlenmez.
const MAX_BYTES: usize = 8 << 20;
/// Bundan büyük belge her tuşta değil, yazmaya ara verilince yeniden okunur.
const LIVE_BYTES: usize = 200 << 10;
const PAUSE: Duration = Duration::from_millis(300);
/// Kare başına ekran dışındaki blokları ölçme süresi.
const MEASURE: Duration = Duration::from_millis(6);
const MAX_WIDTH: f32 = 880.0;
/// Kip çubuğunun ve düğmelerinin yüksekliği.
const BAR: f32 = 39.0;
const MODE: f32 = 28.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Edit,
    Both,
    Preview,
}

/// Belgenin metin dışındaki görünümü.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Markdown,
    Table,
    Tree,
    Http,
}

/// Bir sekmenin önizlemesi.
#[derive(Default)]
pub struct Preview {
    pub mode: Mode,
    key: Option<DocKey>,
    /// Okunmayı bekleyen sürüm ve görüldüğü an.
    pending: Option<(DocKey, Instant)>,
    tops: Vec<Top>,
    len: usize,
    /// Ölçülen yükseklikler; genişlik ya da yazı boyu değişince sıfırlanır.
    heights: Vec<Option<f32>>,
    look: (u32, u32, &'static str),
    code: HashMap<(String, String), Vec<Vec<Span>>>,
    offset: f32,
    /// Editörün izlenen üst konumu.
    pub(crate) followed: Option<usize>,
    /// Editör önizlemenin isteğiyle kayıyor; önizleme onu izlemesin.
    pub(super) quiet: bool,
    pub table: super::table::Table,
    pub tree: super::json_tree::JsonTree,
    pub http: crate::http::client::Client,
    jump: Option<Jump>,
}

enum Jump {
    To(usize),
    By(f32),
}

/// Bir karede blokları çizmek için gerekenler.
struct Draw<'a> {
    theme: &'static Theme,
    p: &'static Palette,
    lang: Lang,
    size: f32,
    code: &'a mut HashMap<(String, String), Vec<Vec<Span>>>,
    clicked: Option<Rc<str>>,
}

fn bold() -> FontFamily {
    FontFamily::Name(crate::fonts::BOLD.into())
}

impl Preview {
    /// Belge değiştiyse yeniden okur; değişmeyen blokların ölçüleri korunur.
    fn update(&mut self, ui: &Ui, key: DocKey, s: &Snapshot) {
        if self.key == Some(key) {
            self.pending = None;
            return;
        }
        if self.key.is_some() && s.len() > LIVE_BYTES {
            let since = match self.pending {
                Some((k, at)) if k == key => at,
                _ => self.pending.insert((key, Instant::now())).1,
            };
            if let Some(wait) = PAUSE.checked_sub(since.elapsed()) {
                ui.ctx().request_repaint_after(wait);
                return;
            }
        }
        self.pending = None;
        self.key = Some(key);
        self.len = s.len();
        let bytes = s.read(0..s.len().min(MAX_BYTES));
        let tops = if s.len() > MAX_BYTES {
            vec![]
        } else {
            markdown::parse(&String::from_utf8_lossy(&bytes))
        };
        let same = |a: &Top, b: &Top| a.block == b.block;
        let head = self
            .tops
            .iter()
            .zip(&tops)
            .take_while(|(a, b)| same(a, b))
            .count();
        let most = self.tops.len().min(tops.len()) - head;
        let tail = self.tops.iter().rev().zip(tops.iter().rev());
        let tail = tail.take(most).take_while(|(a, b)| same(a, b)).count();
        let mut heights = self.heights[..head].to_vec();
        heights.resize(tops.len() - tail, None);
        heights.extend_from_slice(&self.heights[self.tops.len() - tail..]);
        (self.tops, self.heights) = (tops, heights);
        if self.code.len() > 500 {
            self.code.clear();
        }
    }

    /// Ölçülmemiş blok için kaynaktaki uzunluğundan kaba tahmin.
    fn height(&self, i: usize, size: f32, width: f32) -> f32 {
        self.heights[i].unwrap_or_else(|| {
            let end = self.tops.get(i + 1).map_or(self.len, |t| t.at);
            let chars = (width / (size * 0.5)).max(10.0);
            ((end - self.tops[i].at) as f32 / chars).ceil().max(1.0) * size * 1.6
        })
    }

    /// Kaynaktaki konumun önizlemedeki yüksekliği.
    fn y_of(&self, at: usize, size: f32, width: f32, gap: f32) -> f32 {
        let n = self.tops.partition_point(|t| t.at <= at);
        let Some(i) = n.checked_sub(1) else { return 0.0 };
        let above: f32 = (0..i).map(|i| self.height(i, size, width) + gap).sum();
        let end = self.tops.get(n).map_or(self.len, |t| t.at);
        let part = (at - self.tops[i].at) as f32 / (end - self.tops[i].at).max(1) as f32;
        above + part.min(1.0) * self.height(i, size, width)
    }

    /// Önizlemeyi çizer; tıklanan bağlantıyı döner.
    fn show(&mut self, ui: &mut Ui, id: Id, size: f32, lang: Lang, follow: Option<usize>) -> Option<Rc<str>> {
        let theme = theme::current(ui);
        let p = &theme.palette;
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, p.base);
        if self.tops.is_empty() {
            let text = if self.len > MAX_BYTES {
                T::PreviewTooLarge
            } else {
                T::PreviewEmpty
            };
            let font = FontId::proportional(14.0);
            let center = egui::Align2::CENTER_CENTER;
            ui.painter()
                .text(area.center(), center, lang.t(text), font, p.weak);
            return None;
        }
        let side = (size * 1.8).min(area.width() * 0.06);
        let width = (area.width() - 2.0 * side - 14.0).clamp(60.0, MAX_WIDTH);
        let gap = size * 0.75;
        let look = (width as u32, (size * 8.0) as u32, theme.name);
        if self.look != look {
            self.look = look;
            self.heights.fill(None);
        }
        if follow.is_some() && follow != self.followed {
            self.followed = follow;
            self.jump = follow.map(Jump::To);
        }
        let mut scroll = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        let to = self.jump.take().map(|j| match j {
            Jump::To(at) => self.y_of(at, size, width, gap),
            Jump::By(d) => self.offset + d,
        });
        if let Some(y) = to {
            let heights = (0..self.tops.len()).map(|i| self.height(i, size, width) + gap);
            let most = heights.sum::<f32>() + 2.0 * side - area.height();
            scroll = scroll.vertical_scroll_offset(y.min(most).max(0.0));
        }
        let started = Instant::now();
        let mut code = std::mem::take(&mut self.code);
        let mut draw = Draw {
            theme,
            p,
            lang,
            size,
            code: &mut code,
            clicked: None,
        };
        let out = scroll.show_viewport(ui, |ui, view| {
            let origin = ui.max_rect().left_top();
            let left = origin.x + side.max((area.width() - width) / 2.0);
            let mut y = side;
            let mut late = false;
            for i in 0..self.tops.len() {
                let h = self.height(i, size, width);
                let seen = y + h >= view.min.y - 50.0 && y <= view.max.y + 50.0;
                let measure = self.heights[i].is_none();
                if seen || (measure && started.elapsed() < MEASURE) {
                    let rect = Rect::from_min_size(pos2(left, origin.y + y), vec2(width, f32::INFINITY));
                    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(("block", i)));
                    draw.block(&mut ui, &self.tops[i].block);
                    self.heights[i] = Some(ui.min_rect().height());
                } else {
                    late |= measure;
                }
                y += self.height(i, size, width) + gap;
            }
            if late {
                ui.ctx().request_repaint();
            }
            let all = Rect::from_min_size(origin, vec2(area.width() - 14.0, y + side));
            ui.allocate_rect(all, Sense::hover());
        });
        self.offset = out.state.clamped_offset().y;
        let clicked = draw.clicked;
        self.code = code;
        clicked
    }

    /// `#başlık` bağlantısına gider.
    fn go_to_heading(&mut self, anchor: &str) {
        let anchor = percent_decode(anchor).to_lowercase();
        let found = self
            .tops
            .iter()
            .find(|t| matches!(&t.block, Block::Heading(_, i) if slug(i) == anchor));
        self.jump = found.map(|t| Jump::To(t.at));
    }
}

impl Draw<'_> {
    fn job(&self, runs: &Inline, size: f32, strong: bool, color: Color32) -> LayoutJob {
        let mut job = LayoutJob::default();
        for r in runs {
            let s = &r.style;
            let family = if s.code {
                FontFamily::Monospace
            } else if s.bold || strong {
                bold()
            } else {
                FontFamily::Proportional
            };
            let color = if s.link.is_some() { self.p.accent } else { color };
            let line = Stroke::new(1.0, color);
            let on = |yes: bool| if yes { line } else { Stroke::NONE };
            let format = TextFormat {
                font_id: FontId::new(if s.code { size * 0.92 } else { size }, family),
                line_height: Some((size * 1.5).round()),
                color,
                background: if s.code {
                    self.p.hover
                } else {
                    Color32::TRANSPARENT
                },
                italics: s.italic,
                underline: on(s.link.is_some()),
                strikethrough: on(s.strike),
                valign: Align::Center,
                ..Default::default()
            };
            job.append(&r.text, 0.0, format);
        }
        job
    }

    fn text(&mut self, ui: &mut Ui, runs: &Inline, size: f32, strong: bool, color: Color32) {
        let job = self.job(runs, size, strong, color);
        let (at, galley, r) = Label::new(job).wrap().selectable(true).layout_in_ui(ui);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text_of(runs)));
        let link = r
            .hover_pos()
            .filter(|_| runs.iter().any(|r| r.style.link.is_some()))
            .and_then(|pos| {
                let pos = pos - at;
                let inside = galley.rows.iter().any(|r| r.rect().contains(pos.to_pos2()));
                let index = galley.cursor_from_pos(pos).index;
                inside.then(|| link_at(runs, index.into())).flatten()
            });
        LabelSelectionState::label_text_selection(ui, &r, at, galley, color, Stroke::NONE);
        if let Some(link) = link {
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            if r.clicked() {
                self.clicked = Some(link.clone());
            }
            r.on_hover_text(&*link);
        }
    }

    /// Soldan `indent` kadar içeride çizer.
    fn inside(&mut self, ui: &mut Ui, indent: f32, blocks: &[Block], color: Color32) -> Rect {
        let mut rect = ui.available_rect_before_wrap();
        rect.min.x = (rect.min.x + indent).min(rect.max.x - 40.0);
        let r = ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            for (i, b) in blocks.iter().enumerate() {
                if i > 0 {
                    ui.add_space(self.size * 0.4);
                }
                ui.push_id(i, |ui| self.block_in(ui, b, color));
            }
        });
        r.response.rect
    }

    fn block(&mut self, ui: &mut Ui, b: &Block) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        self.block_in(ui, b, self.p.text);
    }

    fn block_in(&mut self, ui: &mut Ui, b: &Block, color: Color32) {
        let size = self.size;
        match b {
            Block::Para(i) => self.text(ui, i, size, false, color),
            Block::Heading(level, i) => {
                let k = [2.0, 1.55, 1.3, 1.12, 1.0, 0.9][usize::from(*level - 1)];
                ui.add_space(size * 0.4);
                self.text(ui, i, (size * k).round(), true, color);
                if *level < 3 {
                    ui.add_space(size * 0.25);
                    self.rule(ui, 1.0);
                }
            }
            Block::Rule => {
                ui.add_space(size * 0.5);
                self.rule(ui, 2.0);
                ui.add_space(size * 0.5);
            }
            Block::Code { lang, text } => self.code(ui, lang, text),
            Block::Quote(note, blocks) => {
                let top = ui.cursor().min;
                let (bar, title) = match note {
                    None => (self.p.border, None),
                    Some(Note::Info) => (self.theme.editor.diff.ticks[2], Some(T::NoteNote)),
                    Some(Note::Tip) => (self.theme.editor.diff.ticks[0], Some(T::NoteTip)),
                    Some(Note::Important) => (self.p.accent, Some(T::NoteImportant)),
                    Some(Note::Warning) => (self.p.warn, Some(T::NoteWarning)),
                    Some(Note::Caution) => (self.p.error, Some(T::NoteCaution)),
                };
                let color = if title.is_some() { color } else { self.p.weak };
                if let Some(t) = title {
                    let text = vec![Run {
                        text: format!("   {}", self.lang.t(t)),
                        style: Style::default(),
                    }];
                    self.text(ui, &text, size, true, bar);
                }
                let r = self.inside(ui, size, blocks, color);
                let line = Rect::from_min_max(top, pos2(top.x + 3.0, r.bottom().max(top.y + size)));
                ui.painter().rect_filled(line, 1.5, bar);
            }
            Block::List { start, items } => {
                let last = start.unwrap_or(0) + items.len() as u64;
                let digits = last.to_string().len() as f32;
                let indent = size * start.map_or(1.5, |_| 1.1 + 0.55 * digits);
                for (n, item) in items.iter().enumerate() {
                    if n > 0 {
                        ui.add_space(size * 0.2);
                    }
                    let top = ui.cursor().min;
                    let mid = top.y + (size * 1.5).round() / 2.0;
                    ui.push_id(n, |ui| self.inside(ui, indent, &item.blocks, color));
                    if ui.cursor().min.y == top.y {
                        ui.add_space(size * 1.5);
                    }
                    let end = top.x + indent - size * 0.45;
                    let g = ui.painter();
                    match (item.task, start) {
                        (Some(on), _) => {
                            let c = pos2(end - size * 0.35, mid);
                            paint_check(g, Rect::from_center_size(c, vec2(size, size) * 0.85), on, self.p);
                        }
                        (None, Some(first)) => {
                            let font = FontId::proportional(size);
                            let text = format!("{}.", first + n as u64);
                            g.text(
                                pos2(end + size * 0.1, mid),
                                egui::Align2::RIGHT_CENTER,
                                text,
                                font,
                                self.p.weak,
                            );
                        }
                        (None, None) => {
                            g.circle_filled(pos2(end - size * 0.25, mid), size * 0.17, self.p.weak);
                        }
                    }
                }
            }
            Block::Table { align, rows } => self.table(ui, align, rows, color),
        }
    }

    fn rule(&self, ui: &mut Ui, width: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), width), Sense::hover());
        ui.painter().rect_filled(r, 0.0, self.p.border);
    }

    fn code(&mut self, ui: &mut Ui, lang: &str, text: &str) {
        let key = (lang.to_owned(), text.to_owned());
        let spans = self.code.entry(key).or_insert_with(|| colors(lang, text));
        let t = &self.theme.editor;
        let mut job = LayoutJob::default();
        let format = |color| TextFormat {
            font_id: FontId::monospace(self.size * 0.92),
            line_height: Some((self.size * 1.4).round()),
            color,
            ..Default::default()
        };
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                job.append("\n", 0.0, format(t.foreground));
            }
            let line = line.strip_suffix('\r').unwrap_or(line);
            let mut at = 0;
            for s in spans.get(i).into_iter().flatten() {
                let end = s.range.end.min(line.len());
                if let Some(part) = line.get(at..end) {
                    job.append(part, 0.0, format(t.token(s.kind)));
                    at = end;
                }
            }
            job.append(&line[at..], 0.0, format(t.foreground));
        }
        egui::Frame::new()
            .fill(self.p.panel)
            .stroke(Stroke::new(1.0, self.p.border))
            .corner_radius(6)
            .inner_margin(Margin::same((self.size * 0.7) as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::horizontal()
                    .id_salt("code")
                    .auto_shrink([false, true])
                    .show(ui, |ui| ui.add(Label::new(job).extend().selectable(true)));
            });
    }

    fn table(&mut self, ui: &mut Ui, align: &[Alignment], rows: &[Vec<Inline>], color: Color32) {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let (size, pad) = (self.size, vec2(self.size * 0.7, self.size * 0.35));
        let mut widths = vec![size; columns];
        for (n, row) in rows.iter().enumerate() {
            for (w, cell) in widths.iter_mut().zip(row) {
                let job = self.job(cell, size, n == 0, color);
                *w = w.max(ui.painter().layout_job(job).size().x.ceil() + 1.0);
            }
        }
        // Sığmayan tabloda geniş sütunlar daralır, dar olanlar kalır.
        let room = (ui.available_width() - 2.0 * pad.x * columns as f32).max(columns as f32 * 20.0);
        let mut cap = f32::INFINITY;
        if widths.iter().sum::<f32>() > room {
            let mut sorted = widths.clone();
            sorted.sort_by(f32::total_cmp);
            let mut left = room;
            for (i, w) in sorted.iter().enumerate() {
                cap = left / (columns - i) as f32;
                if *w > cap {
                    break;
                }
                left -= w;
            }
        }
        widths.iter_mut().for_each(|w| *w = w.min(cap));
        let total: f32 = widths.iter().map(|w| w + 2.0 * pad.x).sum();
        let line = Stroke::new(1.0, self.p.border);
        for (n, row) in rows.iter().enumerate() {
            let height = row.iter().zip(&widths).map(|(cell, w)| {
                let mut job = self.job(cell, size, n == 0, color);
                job.wrap.max_width = *w;
                ui.painter().layout_job(job).size().y
            });
            let height = height.fold(size * 1.5, f32::max) + 2.0 * pad.y;
            let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
            if n % 2 == 0 {
                let fill = if n == 0 { self.p.hover } else { self.p.panel };
                ui.painter().rect_filled(rect, 0.0, fill);
            }
            let mut x = rect.left();
            for (i, w) in widths.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w + 2.0 * pad.x, height));
                ui.painter()
                    .rect_stroke(cell, 0.0, line, egui::StrokeKind::Middle);
                x = cell.right();
                let Some(text) = row.get(i) else { continue };
                let layout = egui::Layout::top_down(match align.get(i) {
                    Some(Alignment::Center) => Align::Center,
                    Some(Alignment::Right) => Align::Max,
                    _ => Align::Min,
                });
                let builder = UiBuilder::new()
                    .max_rect(cell.shrink2(pad))
                    .layout(layout)
                    .id_salt((n, i));
                self.text(&mut ui.new_child(builder), text, size, n == 0, color);
            }
        }
    }
}

/// `index`. karakterin sağındaki ya da solundaki bağlantı.
fn link_at(runs: &Inline, index: usize) -> Option<Rc<str>> {
    let mut at = 0;
    runs.iter().find_map(|r| {
        let from = at;
        at += r.text.chars().count();
        r.style.link.clone().filter(|_| (from..=at).contains(&index))
    })
}

/// Kod bloğunun satır satır renkleri.
pub(super) fn colors(lang: &str, text: &str) -> Vec<Vec<Span>> {
    if lang.is_empty() {
        return vec![];
    }
    let named = rp_syntax::languages()
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(lang));
    let by_extension = || rp_syntax::detect(Some(format!("x.{lang}").as_ref()), "");
    let language = named.copied().unwrap_or_else(by_extension);
    let s = Buffer::from_bytes(text.as_bytes().to_vec()).snapshot();
    let lines = s.line_count();
    // Yetişmeyen satırlar renksiz kalır.
    Highlighter::new(language)
        .highlight(&s, 0..lines, Duration::from_millis(30))
        .0
}

impl App {
    /// Önizlemesi olan belge mi?
    /// Belgenin dilinde metinden başka bir görünüm varsa hangisi olduğu.
    pub fn preview_kind(&self, id: DocId) -> Option<Kind> {
        let d = self.ws.docs.get(&id).filter(|d| d.opened && !d.locked)?;
        let kind = match d.hl.language().name {
            "Markdown" => Kind::Markdown,
            "JSON" => Kind::Tree,
            "HTTP" => Kind::Http,
            "CSV" | "TSV" | "CSV (Semicolon)" | "CSV (Pipe)" => Kind::Table,
            _ => return None,
        };
        (!self.is_comparing()).then_some(kind)
    }
    pub fn has_preview(&self, id: DocId) -> bool {
        self.preview_kind(id).is_some()
    }
    /// Metnin görünmediği kipte kopyalama ve arama görünümün kendisinde yapılır.
    pub fn run_in_preview(&mut self, cmd: Cmd) -> bool {
        let kind = self.ws.active_id().and_then(|id| self.preview_kind(id));
        let Some((tab, _)) = self.ws.active_mut() else {
            return false;
        };
        match (kind, cmd) {
            (Some(Kind::Table), Cmd::Find | Cmd::FilterLines) => tab.preview.table.focus_filter = true,
            (Some(Kind::Tree), Cmd::Find | Cmd::FilterLines) => tab.preview.tree.focus_find = true,
            (Some(Kind::Tree), Cmd::Edit(Command::Copy)) => tab.preview.tree.copy = true,
            (Some(Kind::Table), Cmd::Edit(Command::Copy)) => tab.preview.table.copy = true,
            _ => return false,
        }
        true
    }

    /// Etkin sekmenin geçerli kipi.
    pub fn preview_mode(&self) -> Mode {
        let tab = self.ws.active_tab().filter(|t| self.has_preview(t.doc));
        tab.map_or(Mode::Edit, |t| t.preview.mode)
    }

    pub fn set_preview(&mut self, mode: Mode) {
        if let Some((tab, _)) = self.ws.active_mut() {
            tab.preview.mode = mode;
            // Kip değişince önizleme editörün bulunduğu yere gelir.
            tab.preview.followed = None;
            self.focus_editor = true;
        }
    }

    /// Bölmenin üstündeki kip düğmeleri.
    pub(super) fn preview_bar(&mut self, ui: &mut Ui, pane: usize, id: DocId) -> Mode {
        let Some(tab) = self.ws.panes.get_mut(pane).and_then(|p| p.tabs.get_mut(p.active)) else {
            return Mode::Edit;
        };
        // Arama sonucu gibi bir konuma gidilecekse editör gerekir.
        if tab.goto.is_some() && tab.preview.mode == Mode::Preview {
            tab.preview.mode = Mode::Edit;
        }
        let mode = tab.preview.mode;
        let Some(kind) = self.preview_kind(id) else {
            return Mode::Edit;
        };
        let (only, icon) = match kind {
            Kind::Markdown => (T::PreviewOnly, Tool::Eye),
            Kind::Table => (T::TableOnly, Tool::Table),
            Kind::Tree => (T::TreeOnly, Tool::Tree),
            Kind::Http => (T::HttpOnly, Tool::Send),
        };
        let p = theme::of(ui);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, p.base);
        ui.painter()
            .hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, p.border));
        let mut chosen = None;
        let mut at = Rect::from_min_size(
            pos2(bar.left() + 8.0, bar.top() + (BAR - 1.0 - MODE) / 2.0),
            vec2(MODE + 4.0, MODE),
        );
        for (m, label, icon) in [
            (Mode::Edit, T::PreviewEdit, Tool::Pencil),
            (Mode::Both, T::PreviewBoth, Tool::TextAndPreview),
            (Mode::Preview, only, icon),
        ] {
            let name = self.t(label);
            let r = ui.interact(at, ui.scope_id().with(("mode", pane, m as u8)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, m == mode, name));
            if m == mode || r.hovered() || r.has_focus() {
                let back = if r.hovered() { p.pressed } else { p.hover };
                ui.painter().rect_filled(at, 4.0, back);
            }
            let color = if m == mode {
                p.accent
            } else {
                p.text.gamma_multiply(0.9)
            };
            tools::paint(ui, icon, at.center(), 20.0, color);
            if r.clicked() {
                chosen = Some(m);
            }
            let key = commands::find(Cmd::Preview).map(|d| d.shortcut_text());
            r.on_hover_text(match key {
                Some(k) if m == Mode::Preview && !k.is_empty() => format!("{name} ({k})"),
                _ => name.to_owned(),
            });
            at = at.translate(vec2(at.width() + 2.0, 0.0));
        }
        if let Some(m) = chosen {
            self.ws.focused = pane;
            self.set_preview(m);
            return m;
        }
        mode
    }

    pub(super) fn preview(&mut self, ui: &mut Ui, pane: usize, id: DocId, mode: Mode) {
        let rect = ui.available_rect_before_wrap();
        let (press, ctrl_wheel) = ui.input(|i| {
            let inside = i.pointer.latest_pos().is_some_and(|p| rect.contains(p));
            let wheel = i.events.iter().map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. }
                    if inside && (modifiers.ctrl || modifiers.command) =>
                {
                    delta.y
                }
                _ => 0.0,
            });
            (inside && i.pointer.any_pressed(), wheel.sum::<f32>())
        });
        let modal = self.has_modal();
        if !modal && ctrl_wheel != 0.0 && ui.rect_contains_pointer(rect) {
            self.zoom(ctrl_wheel.signum() as i32);
        }
        if press && !modal && ui.rect_contains_pointer(rect) {
            self.ws.focused = pane;
        }
        let size = (self.settings.editor_font_size() + 1.0).max(8.0);
        let lang = self.lang;
        let alone = mode == Mode::Preview && self.ws.focused == pane && !modal;
        if alone {
            self.focus_editor = false;
        }
        let kind = self.preview_kind(id);
        let tabs = self.ws.panes.get_mut(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        let Some(doc) = self.ws.docs.get(&id) else { return };
        // Tablo ve ağaç imlecin bulunduğu kaydı, Markdown ekranın üstünü izler.
        let top = if kind == Some(Kind::Markdown) {
            tab.view.visible_range().start
        } else {
            tab.view.primary().head
        };
        if std::mem::take(&mut tab.preview.quiet) {
            tab.preview.followed = Some(top);
        }
        let follow = (mode == Mode::Both || tab.preview.followed.is_none()).then_some(top);
        if kind == Some(Kind::Table) {
            return self.table(ui, pane, size, alone, follow);
        }
        if kind == Some(Kind::Tree) {
            return self.json_tree(ui, pane, size, alone, follow);
        }
        if kind == Some(Kind::Http) {
            return self.http_view(ui, pane, follow);
        }
        let s = doc.buffer.snapshot();
        let view = &mut tab.preview;
        if !doc.loading {
            view.update(ui, doc.key(), &s);
        }
        if alone && ui.memory(|m| m.focused().is_none()) {
            let page = rect.height() * 0.9;
            for (key, by) in [
                (Key::ArrowDown, 40.0),
                (Key::ArrowUp, -40.0),
                (Key::PageDown, page),
                (Key::PageUp, -page),
                (Key::Space, page),
                (Key::Home, -1e9),
                (Key::End, 1e9),
            ] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    view.jump = Some(Jump::By(by));
                }
            }
        }
        let clicked = view.show(ui, Id::unique(("preview", pane, id.0)), size, lang, follow);
        if let Some(link) = clicked {
            self.open_link(ui.ctx(), pane, id, &link);
        }
    }

    /// Web adresini tarayıcıda, komşu dosyayı sekmede açar; `#başlık` önizlemeyi kaydırır.
    fn open_link(&mut self, ctx: &egui::Context, pane: usize, id: DocId, link: &str) {
        let lower = link.to_ascii_lowercase();
        if ["http://", "https://", "mailto:"]
            .iter()
            .any(|s| lower.starts_with(s))
        {
            ctx.open_url(egui::OpenUrl::new_tab(link));
            return;
        }
        if let Some(anchor) = link.strip_prefix('#') {
            let tabs = self.ws.panes.get_mut(pane);
            if let Some(t) = tabs.and_then(|p| p.tabs.get_mut(p.active)) {
                t.preview.go_to_heading(anchor);
                ctx.request_repaint();
            }
            return;
        }
        let file = link.split(['#', '?']).next().unwrap_or_default();
        let dir = self.ws.docs.get(&id).and_then(|d| d.path.as_ref()?.parent());
        // Başka şemalar (`file:`, `ms-settings:`...) çalıştırılmaz.
        if let Some(dir) = dir.filter(|_| !file.is_empty() && !file.contains(':')) {
            let path = dir.join(percent_decode(file));
            let path = std::path::absolute(&path).unwrap_or(path);
            let image = path.extension().is_some_and(|e| {
                let e = e.to_ascii_lowercase();
                ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"]
                    .iter()
                    .any(|i| e == *i)
            });
            if image {
                // Resim metin olarak açılmaz; klasöründe gösterilir.
                if let Err(e) = crate::platform::reveal(&path) {
                    self.toasts.error(e.to_string());
                }
                return;
            }
            self.open_with(path, None, IfMissing::Error);
        }
    }
}
