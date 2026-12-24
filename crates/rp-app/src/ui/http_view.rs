//! HTTP isteğinin formu ve yanıtı. Form belgenin metnini düzenler; dosya her zaman metindir.
use super::preview::colors;
use super::table::show_in_text;
use super::widgets::{Icon, icon_button, primary_button, row, switch, text_in, toggle};
use crate::app::App;
use crate::http::check::Checked;
use crate::http::client::Client;
use crate::http::send::{Response, TIMEOUT, reason};
use crate::http::{self, METHODS, Row};
use crate::i18n::{Lang, T, fill, number};
use crate::theme::{self, Palette, Theme};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Button, Color32, CursorIcon, DragValue, FontId, Id, Key, Layout, Modifiers, Popup, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use rp_editor::EditorOptions;
use rp_syntax::Span;

/// İstek listesinin yan sütun olarak sığdığı genişlik.
const WIDE: f32 = 780.0;
const LIST: f32 = 210.0;
const PAD: f32 = 10.0;
/// Formda düzenlenen en büyük gövde.
const MAX_BODY: usize = 100 << 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormPage {
    #[default]
    Params,
    Auth,
    Headers,
    Body,
    Tests,
    Options,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplyPage {
    #[default]
    Body,
    Headers,
    Tests,
}

/// Formun belgede yer almayan durumu.
pub struct Look {
    pub page: FormPage,
    pub reply: ReplyPage,
    /// Formun yükseklikteki payı.
    split: f32,
    pub focus_url: bool,
    /// Gövdenin renkleri: dil ve metin değişince yenilenir.
    colors: Option<(&'static str, String, Vec<Vec<Span>>)>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            page: FormPage::default(),
            reply: ReplyPage::default(),
            split: 0.42,
            focus_url: false,
            colors: None,
        }
    }
}

enum Act {
    Select(usize),
    Add,
    Send,
    SendAll,
    Cancel,
    Curl,
    Forget,
    Env(Option<String>),
    ReadEnvs,
    OpenReply,
    Copy(String),
    /// Form değişti; belgeye yazılır.
    Write,
}

/// Yanıtın durumuna göre renk.
fn tone(status: u16, theme: &Theme) -> Color32 {
    match status {
        0..=299 => theme.editor.diff.ticks[0],
        300..=399 => theme.palette.accent,
        400..=499 => theme.palette.warn,
        _ => theme.palette.error,
    }
}

fn method_color(m: &str, theme: &Theme) -> Color32 {
    match m {
        "GET" | "HEAD" | "OPTIONS" => theme.editor.diff.ticks[0],
        "DELETE" => theme.palette.error,
        "POST" => theme.palette.warn,
        _ => theme.palette.accent,
    }
}

fn bytes(n: usize) -> String {
    match n {
        0..=1023 => format!("{} B", number(n)),
        1024..=1_048_575 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1_048_576.0),
    }
}

fn millis(r: &Response) -> String {
    match r.time.as_millis() {
        ms @ 0..=9999 => format!("{ms} ms"),
        ms => format!("{:.1} s", ms as f64 / 1000.0),
    }
}

/// Sayfa seçen düğme; seçilinin altında çizgi bulunur.
fn page<P: PartialEq + Copy>(ui: &mut Ui, now: &mut P, to: P, name: &str, count: Option<String>) {
    let p = theme::of(ui);
    let on = *now == to;
    let text = |t: &str, c| {
        ui.painter()
            .layout_no_wrap(t.to_owned(), FontId::proportional(13.0), c)
    };
    let label = text(name, if on { p.text } else { p.weak });
    let count = count.map(|c| text(&c, p.accent));
    let width = label.size().x + count.as_ref().map_or(0.0, |c| c.size().x + 5.0);
    let (rect, r) = ui.allocate_exact_size(vec2(width + 14.0, 26.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, on, name));
    let g = ui.painter();
    if r.hovered() || r.has_focus() {
        g.rect_filled(rect, 4.0, p.hover);
    }
    let mut at = pos2(rect.left() + 7.0, rect.center().y - label.size().y / 2.0);
    let step = label.size().x + 5.0;
    g.galley(at, label, p.text);
    if let Some(c) = count {
        at.x += step;
        g.galley(at, c, p.accent);
    }
    if on {
        let line = Rect::from_min_max(
            pos2(rect.left() + 7.0, rect.bottom() - 2.0),
            rect.right_bottom() - vec2(7.0, 0.0),
        );
        g.rect_filled(line, 1.0, p.accent);
    }
    if r.clicked() {
        *now = to;
    }
}

/// Menü açan düğme. Ok, yazı tipinde bulunmayabileceği için çizilir.
fn drop_button(ui: &mut Ui, text: String, color: Color32, width: f32) -> egui::Response {
    let arrow = egui::IdSalt::new("arrow");
    let height = if width > 0.0 { 28.0 } else { 0.0 };
    let button = Button::new((
        RichText::new(text).color(color),
        egui::Atom::custom(arrow, vec2(12.0, 12.0)),
    ));
    let r = button.min_size(vec2(width, height)).atom_ui(ui);
    if let Some(rect) = r.rect(arrow) {
        super::widgets::paint(ui, Icon::Down, rect.center(), 13.0, color);
    }
    r.response
}

/// Tek satırlık alan.
fn field(ui: &mut Ui, id: Id, text: &mut String, width: f32, hint: &str, name: &str) -> egui::Response {
    let edit = TextEdit::singleline(text)
        .id(id)
        .desired_width(width)
        .min_size(vec2(0.0, 26.0))
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(hint)
        .font(FontId::monospace(12.5));
    let r = ui.add(edit);
    let value = text.clone();
    r.widget_info(|| WidgetInfo {
        label: Some(name.to_owned()),
        current_text_value: Some(value.clone()),
        ..WidgetInfo::new(egui::Role::TextInput)
    });
    r
}

/// Ad ve değer satırları; sonda her zaman boş bir satır durur. Değişiklik varsa `true`.
fn pairs(
    ui: &mut Ui,
    id: Id,
    rows: &mut Vec<(Option<bool>, String, String)>,
    hints: (&str, &str),
    switchable: bool,
    lang: Lang,
) -> bool {
    let mut changed = false;
    rows.push((switchable.then_some(true), String::new(), String::new()));
    let last = rows.len() - 1;
    let mut remove = None;
    for (i, (on, name, value)) in rows.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(on) = on {
                let r = ui.add_enabled(i != last, egui::Checkbox::without_text(on));
                r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, *on, lang.t(T::HttpUse)));
                changed |= r.changed();
            }
            let width = (ui.available_width() - 36.0).max(80.0);
            let (a, b) = (width * 0.36, width * 0.64);
            changed |= field(
                ui,
                id.with((i, 0)),
                name,
                a,
                hints.0,
                &format!("{} {}", hints.0, i + 1),
            )
            .changed();
            changed |= field(
                ui,
                id.with((i, 1)),
                value,
                b,
                hints.1,
                &format!("{} {}", hints.1, i + 1),
            )
            .changed();
            if i != last && icon_button(ui, Icon::Close, lang.t(T::HttpRemove)).clicked() {
                remove = Some(i);
            }
        });
    }
    if rows[last].1.is_empty() && rows[last].2.is_empty() {
        rows.pop();
    }
    if let Some(i) = remove {
        rows.remove(i);
    }
    changed || remove.is_some()
}

/// `Authorization` başlığının formdaki karşılığı.
#[derive(Clone, PartialEq)]
enum Auth {
    None,
    Bearer(String),
    Basic(String, String),
    Other(String),
}

impl Auth {
    fn read(value: Option<&str>) -> Self {
        let Some(v) = value else { return Self::None };
        let (scheme, rest) = v.split_once(' ').unwrap_or((v, ""));
        let rest = rest.trim();
        if scheme.eq_ignore_ascii_case("bearer") {
            return Self::Bearer(rest.to_owned());
        }
        if scheme.eq_ignore_ascii_case("basic") {
            let decoded = || String::from_utf8(rp_ops::base64_decode(rest.as_bytes())?).ok();
            let plain = if rest.contains([':', ' ']) || rest.is_empty() {
                Some(rest.to_owned())
            } else {
                decoded().filter(|d| d.contains(':'))
            };
            if let Some(p) = plain {
                let at = p.find([':', ' ']).unwrap_or(p.len());
                let password = p.get(at + 1..).unwrap_or("");
                return Self::Basic(p[..at].to_owned(), password.to_owned());
            }
        }
        Self::Other(v.to_owned())
    }
    fn write(&self) -> Option<String> {
        Some(match self {
            Self::None => return None,
            Self::Bearer(t) => format!("Bearer {}", t.trim()).trim_end().to_owned(),
            Self::Basic(u, p) => format!("Basic {u}:{p}"),
            Self::Other(v) => v.clone(),
        })
    }
}

fn set_header(rows: &mut Vec<Row>, wanted: &str, value: Option<String>) {
    let is = |r: &Row| matches!(r, Row::Header { on: true, name, .. } if name.eq_ignore_ascii_case(wanted));
    match (rows.iter().position(is), value) {
        (Some(i), Some(v)) => {
            if let Row::Header { value, .. } = &mut rows[i] {
                *value = v;
            }
        }
        (Some(i), None) => {
            rows.remove(i);
        }
        (None, Some(value)) => rows.push(Row::Header {
            on: true,
            name: wanted.to_owned(),
            value,
        }),
        (None, None) => {}
    }
}

impl App {
    pub(super) fn http_view(&mut self, ui: &mut Ui, pane: usize, follow: Option<usize>) {
        let lang = self.lang;
        let modal = self.has_modal();
        let tabs = self.ws.panes.get(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get(p.active)) else {
            return;
        };
        let Some(doc) = self.ws.docs.get(&tab.doc) else {
            return;
        };
        let locked = doc.loading || doc.read_only();
        let mut options = self.editor_options(doc);
        (options.read_only, options.minimap, options.ruler) = (true, false, 0);
        (options.stick_to_end, options.log_levels) = (false, false);
        let (key, s) = (doc.key(), doc.buffer.snapshot());
        let dir = doc.path.as_ref().and_then(|p| p.parent()).map(Into::into);
        let failure = {
            let failed = tab.preview.http.outcome().and_then(|o| o.result.as_ref().err());
            failed.map(|f| self.http_failure(f))
        };
        let Some(tab) = self.ws.panes.get_mut(pane).and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        let c = &mut tab.preview.http;
        if !doc.loading {
            c.update(key, &s);
        }
        if !c.knows_envs() {
            c.read_envs(&self.jobs, dir.clone());
        }
        if let Some(at) = follow.filter(|_| tab.preview.followed != follow) {
            tab.preview.followed = Some(at);
            if let Some(i) = c.file().and_then(|f| f.at(at)) {
                c.selected = i;
                c.update(key, &s);
            }
        }
        let theme = theme::current(ui);
        let p = &theme.palette;
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, p.base);
        let mut act = None;
        if c.count() == 0 {
            c.response_focused = false;
            let center = Rect::from_center_size(area.center(), vec2(area.width() - 20.0, 70.0));
            ui.scope_builder(UiBuilder::new().max_rect(center), |ui| {
                ui.vertical_centered(|ui| {
                    ui.colored_label(p.weak, lang.t(T::HttpEmpty));
                    ui.add_space(8.0);
                    if !doc.loading && primary_button(ui, lang.t(T::HttpAdd)).clicked() {
                        act = Some(Act::Add);
                    }
                });
            });
        } else {
            let mut main = area;
            let wide = area.width() > WIDE;
            if wide {
                main.min.x += LIST;
                let list = area.with_max_x(main.min.x);
                ui.painter().rect_filled(list, 0.0, p.panel);
                ui.painter()
                    .vline(main.min.x - 0.5, area.y_range(), Stroke::new(1.0, p.border));
                let inner = UiBuilder::new()
                    .max_rect(list.shrink2(vec2(6.0, 8.0)))
                    .id_salt("requests");
                ui.scope_builder(inner, |ui| {
                    ui.set_clip_rect(list.intersect(ui.clip_rect()));
                    act = list_column(ui, c, theme, lang);
                });
            }
            let inner = main.shrink2(vec2(PAD, 8.0));
            ui.scope_builder(UiBuilder::new().max_rect(inner).id_salt("request"), |ui| {
                ui.set_clip_rect(main.intersect(ui.clip_rect()));
                ui.spacing_mut().item_spacing.y = 6.0;
                if locked {
                    ui.disable();
                }
                let form = form(ui, c, pane, theme, lang, wide, &options);
                act = form.or(act.take());
            });
            // Odak formda ya da yanıttayken Postman'deki gibi Ctrl+Enter gönderir.
            let here = ui.memory(|m| m.focused()).is_none_or(|f| {
                ui.ctx()
                    .read_response(f)
                    .is_some_and(|r| area.contains(r.rect.center()))
            });
            if here
                && !modal
                && !locked
                && self.ws.focused == pane
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
            {
                act = Some(Act::Send);
            }
        }
        let c = &mut tab.preview.http;
        // Yanıt alanı formdan sonra, kalan yere çizilir.
        if c.count() > 0 {
            let main = if area.width() > WIDE {
                area.with_min_x(area.left() + LIST)
            } else {
                area
            };
            let top = divider(ui, c, main, p);
            let rect = main.with_min_y(top);
            ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt("response"), |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                let a = response(ui, c, theme, lang, &options, failure);
                act = act.take().or(a);
            });
            if c.response_focused {
                self.ws.focused = pane;
            }
        }
        match act {
            None => {}
            Some(Act::Write) => self.write_http(pane),
            Some(Act::Add) => self.add_http(pane),
            Some(Act::Cancel) => c.cancel(),
            Some(Act::Forget) => c.forget(),
            Some(Act::Env(e)) => c.env = e,
            Some(Act::ReadEnvs) => c.read_envs(&self.jobs, dir),
            Some(Act::Copy(t)) => ui.ctx().copy_text(t),
            Some(Act::Send) => self.send_http(pane, false),
            Some(Act::SendAll) => self.send_http(pane, true),
            Some(Act::Curl) => self.copy_curl(pane, ui.ctx()),
            Some(Act::OpenReply) => self.open_response(pane),
            Some(Act::Select(i)) => {
                c.selected = i;
                let at = c.file().and_then(|f| f.requests.get(i)).map(|r| r.line.clone());
                if let Some(at) = at {
                    // Yan yana kipte editör de o isteğe gider.
                    let line = s.line_of(at.start);
                    tab.preview.followed = Some(at.start);
                    let both = tab.preview.mode == super::preview::Mode::Both;
                    if both {
                        show_in_text(tab, at.start..at.start, line, false);
                    }
                }
            }
        }
    }
}

/// Form ile yanıt arasındaki sürüklenen çizgi; yanıtın üst kenarını döner.
fn divider(ui: &Ui, c: &mut Client, area: Rect, p: &Palette) -> f32 {
    let y = split_at(c, area);
    let grab = Rect::from_x_y_ranges(area.x_range(), y - 3.0..=y + 3.0);
    let r = ui.interact(grab, ui.scope_id().with("http_split"), Sense::drag());
    if r.dragged() {
        c.look.split = ((y + r.drag_delta().y - area.top()) / area.height()).clamp(0.2, 0.85);
    }
    let hot = r.hovered() || r.dragged();
    if hot {
        ui.set_cursor_icon(CursorIcon::ResizeVertical);
    }
    let color = if hot { p.accent } else { p.border };
    ui.painter().hline(area.x_range(), y, Stroke::new(1.0, color));
    y + 1.0
}

fn split_at(c: &Client, area: Rect) -> f32 {
    (area.top() + area.height() * c.look.split)
        .max(area.top() + 150.0)
        .round()
}

/// Sonucun küçük işareti.
fn mark(ui: &Ui, c: &Client, i: usize, at: egui::Pos2, theme: &Theme) {
    if c.waiting().is_some_and(|w| w.0 == i) {
        ui.painter()
            .circle_stroke(at, 3.5, Stroke::new(1.5, theme.palette.accent));
    } else if let Some(Some(o)) = c.outcomes.get(i) {
        let ok = theme.editor.diff.ticks[0];
        let color = if o.is_ok() { ok } else { theme.palette.error };
        ui.painter().circle_filled(at, 3.5, color);
    }
}

fn request_row(ui: &mut Ui, c: &Client, i: usize, theme: &Theme) -> bool {
    let p = &theme.palette;
    let Some(d) = c.file().and_then(|f| f.requests.get(i)).map(|r| &r.draft) else {
        return false;
    };
    let title = d.title();
    let (rect, r) = row(ui, 26.0, i == c.selected, &title);
    let y = rect.center().y;
    let short = match d.method.as_str() {
        "DELETE" => "DEL",
        "OPTIONS" => "OPT",
        m => m,
    };
    text_in(
        ui,
        pos2(rect.left() + 6.0, y),
        42.0,
        short,
        11.0,
        method_color(&d.method, theme),
    );
    text_in(
        ui,
        pos2(rect.left() + 50.0, y),
        rect.width() - 68.0,
        &title,
        13.0,
        p.text,
    );
    mark(ui, c, i, pos2(rect.right() - 9.0, y), theme);
    r.clicked()
}

fn summary(c: &Client, lang: Lang) -> Option<String> {
    let done = c.outcomes.iter().flatten().count();
    let ok = c.outcomes.iter().flatten().filter(|o| o.is_ok()).count();
    (done > 1).then(|| fill(lang.t(T::HttpSummary), &[&number(done), &number(ok)]))
}

fn list_column(ui: &mut Ui, c: &Client, theme: &Theme, lang: Lang) -> Option<Act> {
    let mut act = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        if icon_button(ui, Icon::Plus, lang.t(T::HttpAdd)).clicked() {
            act = Some(Act::Add);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let run = Button::new(RichText::new(lang.t(T::HttpRunAll)).size(12.0));
            if ui.add_enabled(!c.is_running(), run).clicked() {
                act = Some(Act::SendAll);
            }
        });
    });
    if let Some(t) = summary(c, lang) {
        ui.label(RichText::new(t).size(12.0).color(theme.palette.weak));
    }
    ui.add_space(4.0);
    ScrollArea::vertical()
        .id_salt("http_list")
        .auto_shrink(false)
        .show_rows(ui, 26.0, c.count(), |ui, rows| {
            for i in rows {
                if request_row(ui, c, i, theme) {
                    act = Some(Act::Select(i));
                }
            }
        });
    act
}

fn form(
    ui: &mut Ui,
    c: &mut Client,
    pane: usize,
    theme: &'static Theme,
    lang: Lang,
    wide: bool,
    o: &EditorOptions,
) -> Option<Act> {
    let p = &theme.palette;
    let t = |k| lang.t(k);
    let id = Id::unique(("http", pane));
    let mut act = None;
    let mut write = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if !wide {
            let list = drop_button(ui, format!("{} / {}", c.selected + 1, c.count()), p.text, 0.0);
            Popup::menu(&list).style(theme::menu_style).show(|ui| {
                ui.set_min_width(280.0);
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for i in 0..c.count() {
                        if request_row(ui, c, i, theme) {
                            act = Some(Act::Select(i));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.button(t(T::HttpAdd)).clicked() {
                    act = Some(Act::Add);
                }
                if ui
                    .add_enabled(!c.is_running(), Button::new(t(T::HttpRunAll)))
                    .clicked()
                {
                    act = Some(Act::SendAll);
                }
                if let Some(t) = summary(c, lang) {
                    ui.label(RichText::new(t).color(p.weak));
                }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = icon_button(ui, Icon::More, t(T::MoreTools));
            Popup::menu(&more).style(theme::menu_style).show(|ui| {
                ui.set_min_width(230.0);
                if ui.button(t(T::HttpCurl)).clicked() {
                    act = Some(Act::Curl);
                }
                if ui.button(t(T::HttpForget)).clicked() {
                    act = Some(Act::Forget);
                }
            });
            let name = c.env.clone().unwrap_or_else(|| t(T::HttpNoEnv).to_owned());
            let color = if c.env.is_some() { p.accent } else { p.weak };
            let env = drop_button(ui, name, color, 0.0);
            env.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t(T::HttpEnv)));
            if env.clicked() {
                act = Some(Act::ReadEnvs);
            }
            Popup::menu(&env).style(theme::menu_style).show(|ui| {
                ui.set_max_width(300.0);
                if ui.selectable_label(c.env.is_none(), t(T::HttpNoEnv)).clicked() {
                    act = Some(Act::Env(None));
                }
                for (name, _) in &c.envs {
                    if ui.selectable_label(c.env.as_ref() == Some(name), name).clicked() {
                        act = Some(Act::Env(Some(name.clone())));
                    }
                }
                ui.separator();
                ui.label(RichText::new(t(T::HttpEnvHint)).size(12.0).color(p.weak));
            });
            let hint = t(T::HttpNameHint);
            let width = ui.available_width().max(40.0);
            write |= field(ui, id.with("name"), &mut c.draft.name, width, hint, hint).changed();
        });
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let color = method_color(&c.draft.method, theme);
        let m = drop_button(ui, c.draft.method.clone(), color, 84.0);
        m.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, t(T::HttpMethod)));
        Popup::menu(&m).style(theme::menu_style).show(|ui| {
            for name in METHODS {
                let text = RichText::new(*name).color(method_color(name, theme));
                if ui.selectable_label(c.draft.method == *name, text).clicked() {
                    c.draft.method = (*name).to_owned();
                    write = true;
                }
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if c.is_running() {
                if ui
                    .add(Button::new(t(T::Cancel)).min_size(vec2(76.0, 28.0)))
                    .clicked()
                {
                    act = Some(Act::Cancel);
                }
            } else {
                ui.spacing_mut().interact_size.y = 28.0;
                ui.spacing_mut().button_padding.x = 16.0;
                if primary_button(ui, t(T::HttpSend))
                    .on_hover_text("Ctrl+Enter")
                    .clicked()
                {
                    act = Some(Act::Send);
                }
            }
            let edit = TextEdit::singleline(&mut c.draft.url)
                .id(id.with("url"))
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, 28.0))
                .align(egui::Align2::LEFT_CENTER)
                .hint_text(t(T::HttpUrlHint))
                .font(FontId::monospace(13.0));
            let r = ui.add(edit);
            let value = c.draft.url.clone();
            r.widget_info(|| WidgetInfo {
                label: Some(t(T::HttpUrl).to_owned()),
                current_text_value: Some(value.clone()),
                ..WidgetInfo::new(egui::Role::TextInput)
            });
            if std::mem::take(&mut c.look.focus_url) {
                r.request_focus();
                let end = egui::text::CCursor::new(c.draft.url.chars().count());
                let mut state = egui::text_edit::TextEditState::load(ui, r.id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ui, r.id);
            }
            if r.changed() {
                c.params = http::params(&c.draft.url);
                write = true;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !c.is_running() {
                act = Some(Act::Send);
            }
        });
    });
    let count = |n: usize| (n > 0).then(|| n.to_string());
    let auth = Auth::read(c.draft.header("authorization"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        let on = c
            .draft
            .rows
            .iter()
            .filter(|r| matches!(r, Row::Header { on: true, .. }))
            .count();
        let changed = c.draft.no_redirect || c.draft.insecure || c.draft.timeout.is_some();
        let dot = |on: bool| on.then(|| "•".to_owned());
        let now = &mut c.look.page;
        page(ui, now, FormPage::Params, t(T::HttpParams), count(c.params.len()));
        page(ui, now, FormPage::Auth, t(T::HttpAuth), dot(auth != Auth::None));
        page(ui, now, FormPage::Headers, t(T::HttpHeaders), count(on));
        page(
            ui,
            now,
            FormPage::Body,
            t(T::HttpBody),
            dot(!c.draft.body.is_empty()),
        );
        let tests = c.draft.tests.len() + c.draft.sets.len();
        page(ui, now, FormPage::Tests, t(T::HttpTests), count(tests));
        page(ui, now, FormPage::Options, t(T::HttpOptions), dot(changed));
    });
    // Alan, yanıtla aradaki çizgide biter.
    let area = ui.max_rect().expand2(vec2(0.0, 8.0));
    let height = (split_at(c, area) - ui.cursor().top() - 6.0).max(20.0);
    let inner = (id.with((c.selected, c.look.page as u8)), height);
    ScrollArea::vertical()
        .id_salt(inner.0)
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            write |= form_page(ui, c, inner.0, inner.1, theme, lang, auth, o);
        });
    if write { Some(Act::Write) } else { act }
}

#[expect(clippy::too_many_arguments, reason = "tek yerden çağrılır")]
fn form_page(
    ui: &mut Ui,
    c: &mut Client,
    id: Id,
    height: f32,
    theme: &'static Theme,
    lang: Lang,
    auth: Auth,
    o: &EditorOptions,
) -> bool {
    let p = &theme.palette;
    let t = |k| lang.t(k);
    let names = (t(T::HttpKey), t(T::HttpValue));
    let d = &mut c.draft;
    match c.look.page {
        FormPage::Params => {
            let mut rows: Vec<_> = c.params.drain(..).map(|(k, v)| (None, k, v)).collect();
            let changed = pairs(ui, id, &mut rows, names, false, lang);
            c.params = rows.into_iter().map(|(_, k, v)| (k, v)).collect();
            if changed {
                d.url = http::with_params(&d.url, &c.params);
            }
            changed
        }
        FormPage::Headers => {
            // Araya yazılmış yorumlar listenin başına alınmadan yerinde kalsın diye ayrı tutulur.
            let mut others: Vec<(usize, Row)> = vec![];
            let mut rows = vec![];
            for r in d.rows.drain(..) {
                match r {
                    Row::Header { on, name, value } => rows.push((Some(on), name, value)),
                    other => others.push((rows.len() + others.len(), other)),
                }
            }
            let changed = pairs(ui, id, &mut rows, names, true, lang);
            let header = |(on, name, value): (Option<bool>, String, String)| Row::Header {
                on: on.unwrap_or(true),
                name,
                value,
            };
            d.rows = rows.into_iter().map(header).collect();
            for (at, other) in others {
                d.rows.insert(at.min(d.rows.len()), other);
            }
            changed
        }
        FormPage::Auth => {
            let mut next = auth.clone();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let text = match &auth {
                    Auth::None => String::new(),
                    Auth::Bearer(t) | Auth::Basic(t, _) | Auth::Other(t) => t.clone(),
                };
                let secret = if let Auth::Basic(_, p) = &auth {
                    p.clone()
                } else {
                    String::new()
                };
                let kind = std::mem::discriminant(&auth);
                for (to, name) in [
                    (Auth::None, t(T::HttpAuthNone)),
                    (Auth::Bearer(text.clone()), "Bearer"),
                    (Auth::Basic(text.clone(), secret), "Basic"),
                    (Auth::Other(text), t(T::HttpAuthOther)),
                ] {
                    let mut on = std::mem::discriminant(&to) == kind;
                    if toggle(ui, &mut on, name, name).clicked() && on {
                        next = to;
                    }
                }
            });
            let width = ui.available_width().min(520.0);
            let line = |ui: &mut Ui, n: u8, text: &mut String, name: &str| {
                field(ui, id.with(n), text, width, name, name);
            };
            match &mut next {
                Auth::None => {}
                Auth::Bearer(v) => line(ui, 0, v, t(T::HttpToken)),
                Auth::Basic(u, v) => {
                    line(ui, 1, u, t(T::HttpUser));
                    line(ui, 2, v, t(T::HttpPassword));
                }
                Auth::Other(v) => line(ui, 3, v, t(T::HttpValue)),
            }
            let hidden = next.write().is_none_or(|v| v.contains("{{"));
            if !hidden {
                let note = fill(t(T::HttpAuthNote), &["{{token}}"]);
                ui.label(RichText::new(note).size(12.0).color(p.weak));
            }
            if next == auth {
                return false;
            }
            // Boş değer satırı da seçimin kaybolmaması için yazılır.
            set_header(&mut d.rows, "Authorization", next.write());
            true
        }
        FormPage::Body => {
            if d.body.len() > MAX_BODY {
                ui.colored_label(p.weak, t(T::HttpBodyLarge));
                return false;
            }
            let kind = d.header("content-type").unwrap_or("").to_ascii_lowercase();
            let json = kind.contains("json") || d.body.trim_start().starts_with(['{', '[']);
            let language = match () {
                () if json => "JSON",
                () if kind.contains("xml") || d.body.trim_start().starts_with("<") => "XML",
                () => "",
            };
            let mut changed = false;
            if json && !d.body.is_empty() {
                let pretty = serde_json::from_str::<serde_json::Value>(&d.body).ok();
                let pretty = pretty.and_then(|v| serde_json::to_string_pretty(&v).ok());
                let differs = pretty.as_ref().is_some_and(|p| *p != d.body);
                if ui
                    .add_enabled(differs, Button::new(t(T::HttpFormat)).small())
                    .clicked()
                    && let Some(p) = pretty
                {
                    d.body = p;
                    changed = true;
                }
            }
            let size = o.font.size;
            let cache = &mut c.look.colors;
            let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                let text = text.as_str();
                if cache.as_ref().is_none_or(|c| c.0 != language || c.1 != text) {
                    *cache = Some((language, text.to_owned(), colors(language, text)));
                }
                let spans = cache.as_ref().map_or(&[][..], |c| &c.2);
                let mut job = paint_code(text, spans, theme, size);
                job.wrap.max_width = wrap;
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let lines = ((height - 34.0) / (size * 1.35)).max(3.0) as usize;
            let r = ui.add(
                TextEdit::multiline(&mut d.body)
                    .id(id)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(lines)
                    .hint_text(t(T::HttpBodyHint))
                    .layouter(&mut layouter),
            );
            let value = d.body.clone();
            r.widget_info(|| WidgetInfo {
                label: Some(t(T::HttpBody).to_owned()),
                current_text_value: Some(value.clone()),
                ..WidgetInfo::new(egui::Role::MultilineTextInput)
            });
            changed | r.changed()
        }
        FormPage::Tests => tests_page(ui, c, id, theme, lang),
        FormPage::Options => {
            let mut changed = false;
            let mut line =
                |ui: &mut Ui, name: &str, tip: Option<&str>, add: &mut dyn FnMut(&mut Ui) -> bool| {
                    ui.horizontal(|ui| {
                        changed |= add(ui);
                        let r = ui.label(name);
                        if let Some(tip) = tip {
                            r.on_hover_text(tip);
                        }
                    });
                };
            let (mut follow, mut verify) = (!d.no_redirect, !d.insecure);
            line(ui, t(T::HttpFollow), None, &mut |ui| {
                switch(ui, &mut follow, t(T::HttpFollow)).changed()
            });
            line(ui, t(T::HttpVerify), Some(t(T::HttpVerifyHint)), &mut |ui| {
                switch(ui, &mut verify, t(T::HttpVerify)).changed()
            });
            (d.no_redirect, d.insecure) = (!follow, !verify);
            let mut time = d.timeout.unwrap_or(TIMEOUT);
            line(ui, t(T::HttpTimeout), None, &mut |ui| {
                ui.add(DragValue::new(&mut time).range(1..=3600)).changed()
            });
            if changed {
                d.timeout = (time != TIMEOUT).then_some(time);
            }
            changed
        }
    }
}

fn tests_page(ui: &mut Ui, c: &mut Client, id: Id, theme: &Theme, lang: Lang) -> bool {
    let p = &theme.palette;
    let t = |k| lang.t(k);
    let d = &mut c.draft;
    let mut changed = false;
    let add = drop_button(ui, t(T::HttpAddTest).to_owned(), p.text, 0.0);
    Popup::menu(&add).style(theme::menu_style).show(|ui| {
        for (name, rule) in [
            (T::HttpTestStatus, "status == 200"),
            (T::HttpTestTime, "time < 500"),
            (T::HttpTestJson, "header Content-Type contains json"),
            (T::HttpTestField, "body.id exists"),
            (T::HttpTestText, "body contains \"\""),
        ] {
            if ui.button(t(name)).clicked() {
                d.tests.push(rule.to_owned());
                changed = true;
            }
        }
    });
    d.tests.push(String::new());
    let last = d.tests.len() - 1;
    let mut remove = None;
    for (i, rule) in d.tests.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let width = (ui.available_width() - 36.0).max(80.0);
            let name = format!("{} {}", t(T::HttpTests), i + 1);
            changed |= field(ui, id.with(("test", i)), rule, width, "status == 200", &name).changed();
            if i != last && icon_button(ui, Icon::Close, t(T::HttpRemove)).clicked() {
                remove = Some(i);
            }
        });
    }
    if d.tests[last].is_empty() {
        d.tests.pop();
    }
    if let Some(i) = remove {
        d.tests.remove(i);
        changed = true;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t(T::HttpSets)).strong());
    let mut rows: Vec<_> = d.sets.drain(..).map(|(k, v)| (None, k, v)).collect();
    changed |= pairs(
        ui,
        id.with("set"),
        &mut rows,
        ("token", "body.token"),
        false,
        lang,
    );
    d.sets = rows.into_iter().map(|(_, k, v)| (k, v)).collect();
    let hint = fill(t(T::HttpSetsHint), &["{{token}}"]);
    ui.label(RichText::new(hint).size(12.0).color(p.weak));
    changed
}

fn paint_code(text: &str, spans: &[Vec<Span>], theme: &Theme, size: f32) -> LayoutJob {
    let t = &theme.editor;
    let format = |color| TextFormat::simple(FontId::monospace(size), color);
    let mut job = LayoutJob::default();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            job.append("\n", 0.0, format(t.foreground));
        }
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
    job
}

fn response(
    ui: &mut Ui,
    c: &mut Client,
    theme: &'static Theme,
    lang: Lang,
    o: &EditorOptions,
    failure: Option<String>,
) -> Option<Act> {
    let p = &theme.palette;
    let t = |k| lang.t(k);
    let mut act = None;
    let center = |ui: &Ui, text: &str, color: Color32| {
        let rect = ui.max_rect().shrink(20.0);
        let font = FontId::proportional(13.5);
        let g = ui.painter().layout(text.to_owned(), font, color, rect.width());
        let at = rect.center() - g.size() / 2.0;
        ui.painter().galley(at, g, color);
    };
    let focused = std::mem::take(&mut c.response_focused);
    if let Some((i, since)) = c.waiting()
        && i == c.selected
    {
        ui.request_repaint_after(std::time::Duration::from_millis(100));
        let secs = format!("{:.1}", since.elapsed().as_secs_f32());
        center(ui, &fill(t(T::HttpWaiting), &[&secs]), p.weak);
        return None;
    }
    let (selected, page_now) = (c.selected, &mut c.look.reply);
    let Some(Some(outcome)) = c.outcomes.get_mut(selected) else {
        center(ui, t(T::HttpNotSent), p.weak);
        return None;
    };
    let r = match (&outcome.result, failure) {
        (Ok(r), _) => r,
        (Err(_), text) => {
            // Seçilip kopyalanabilsin diye etiket olarak yazılır.
            let rect = ui.max_rect().shrink(16.0);
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                ui.colored_label(p.error, text.unwrap_or_default());
            });
            return None;
        }
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, p.panel);
    let passed = outcome.checks.iter().filter(|c| c.ok).count();
    let all = outcome.checks.len();
    let builder = UiBuilder::new().max_rect(bar.shrink2(vec2(PAD, 0.0)));
    ui.scope_builder(builder.layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let words = if r.reason.is_empty() {
            reason(r.status)
        } else {
            &r.reason
        };
        let words: String = words.chars().take(40).collect();
        let status = format!("{} {words}", r.status);
        let status = ui.label(
            RichText::new(status.trim_end())
                .strong()
                .color(tone(r.status, theme)),
        );
        if let Some(to) = &r.moved {
            status.on_hover_text(fill(t(T::HttpMoved), &[to]));
        }
        ui.label(RichText::new(millis(r)).size(12.5).color(p.weak));
        ui.label(RichText::new(bytes(r.size)).size(12.5).color(p.weak));
        ui.spacing_mut().item_spacing.x = 2.0;
        page(ui, page_now, ReplyPage::Body, t(T::HttpBody), None);
        page(
            ui,
            page_now,
            ReplyPage::Headers,
            t(T::HttpHeaders),
            Some(r.headers.len().to_string()),
        );
        let tests = (all > 0).then(|| format!("{passed}/{all}"));
        page(ui, page_now, ReplyPage::Tests, t(T::HttpTests), tests);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(s) = &outcome.shown {
                if icon_button(ui, Icon::Copy, t(T::HttpCopyBody)).clicked() {
                    let s = s.buffer.snapshot();
                    let text = String::from_utf8_lossy(&s.read(0..s.len())).into_owned();
                    act = Some(Act::Copy(text));
                }
                if icon_button(ui, Icon::File, t(T::HttpOpen)).clicked() {
                    act = Some(Act::OpenReply);
                }
            }
        });
    });
    if r.cut {
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.colored_label(p.warn, t(T::HttpCut));
        });
    }
    match *page_now {
        ReplyPage::Body => match &mut outcome.shown {
            _ if r.body.is_empty() => center(ui, t(T::HttpNoBody), p.weak),
            None => center(ui, &fill(t(T::HttpBinary), &[&bytes(r.size)]), p.weak),
            Some(s) => {
                let builder = UiBuilder::new()
                    .max_rect(ui.available_rect_before_wrap())
                    .id_salt(("body", selected));
                let shown = ui.scope_builder(builder, |ui| {
                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                    s.view.ui(ui, &mut s.buffer, &mut s.hl, &theme.editor, o)
                });
                c.response_focused = shown.inner.focused;
                if focused != shown.inner.focused {
                    ui.request_repaint();
                }
            }
        },
        ReplyPage::Headers => {
            ScrollArea::vertical()
                .id_salt("reply_headers")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    for (name, value) in &r.headers {
                        ui.horizontal_top(|ui| {
                            ui.add_space(PAD);
                            let name = RichText::new(name).monospace().size(12.5).color(p.accent);
                            ui.label(name);
                            let value = RichText::new(value).monospace().size(12.5);
                            ui.add(egui::Label::new(value).wrap());
                        });
                        ui.add_space(3.0);
                    }
                });
        }
        ReplyPage::Tests if all == 0 => center(ui, t(T::HttpNoTests), p.weak),
        ReplyPage::Tests => {
            ScrollArea::vertical()
                .id_salt("reply_tests")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    let text = fill(t(T::HttpPassed), &[&passed.to_string(), &all.to_string()]);
                    ui.horizontal(|ui| {
                        ui.add_space(PAD);
                        ui.label(RichText::new(text).color(p.weak));
                    });
                    for c in &outcome.checks {
                        ui.add_space(4.0);
                        check_row(ui, c, theme, lang);
                    }
                });
        }
    }
    act
}

fn check_row(ui: &mut Ui, c: &Checked, theme: &Theme, lang: Lang) {
    let p = &theme.palette;
    ui.horizontal_top(|ui| {
        ui.add_space(PAD);
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
        let (icon, color) = if c.ok {
            (Icon::Check, theme.editor.diff.ticks[0])
        } else {
            (Icon::Close, p.error)
        };
        super::widgets::paint(ui, icon, rect.center(), 14.0, color);
        ui.label(RichText::new(&c.rule).monospace().size(12.5));
        if !c.ok {
            let why = match &c.got {
                _ if c.broken => lang.t(T::HttpBroken).to_owned(),
                Some(g) => fill(lang.t(T::HttpGot), &[g]),
                None => lang.t(T::HttpMissing).to_owned(),
            };
            ui.add(egui::Label::new(RichText::new(why).size(12.5).color(p.error)).wrap());
        }
    });
}
