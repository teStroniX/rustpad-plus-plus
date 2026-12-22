//! Pencerenin altındaki terminal paneli: sekmeler ve kabuğun ekranı.
use super::widgets::{Icon, icon_at, icon_button, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::i18n::T;
use crate::shell::{Clipboard, Session, Size};
use crate::theme::{self, Theme, rgb};
use crate::themes::readable;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, CursorIcon, Event, EventFilter, FontId, Id, Key, MouseWheelUnit, PointerButton, Pos2, Rect,
    Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

const TAB: f32 = 190.0;
const HEAD: f32 = 28.0;
const BAR: f32 = 10.0;
const PAD: f32 = 6.0;

/// Uygulama içindeki terminaller.
pub struct Terminals {
    pub open: bool,
    pub list: Vec<Session>,
    pub active: usize,
    /// Klavye odağı terminale taşınacak.
    pub focus: bool,
    /// Son karede odak terminaldeydi.
    pub focused: bool,
    pub size: Size,
    /// Duran çalıştırma, yerine başlayacak olan ve sekmesinin yeri.
    pub restart: Option<(std::thread::JoinHandle<()>, crate::run::Plan, usize)>,
}

impl Default for Terminals {
    fn default() -> Self {
        Self {
            open: false,
            list: vec![],
            active: 0,
            focus: false,
            focused: false,
            size: Size { cols: 100, rows: 14 },
            restart: None,
        }
    }
}

const DARK: [u32; 16] = [
    0x1e1e1e, 0xe06c75, 0x8cc570, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xd0d4dc, 0x7a8190, 0xf28b93,
    0xa9dc8d, 0xf2d58f, 0x82c4ff, 0xda9bee, 0x7bd3de, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x1f2329, 0xc0322b, 0x3a7a24, 0x8f6400, 0x1f5fbf, 0x9a35a8, 0x0d7480, 0x5b6270, 0x6a7180, 0xd2433b,
    0x43892b, 0x9d7000, 0x2b70d6, 0xab45ba, 0x14828f, 0x33383f,
];

fn indexed(i: u8, dark: bool) -> Color32 {
    let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
    match i {
        0..16 => rgb(if dark { DARK } else { LIGHT }[i as usize]),
        16..232 => {
            let i = i - 16;
            Color32::from_rgb(level(i / 36), level(i / 6 % 6), level(i % 6))
        }
        _ => Color32::from_gray(8 + (i - 232) * 10),
    }
}

fn color(c: Color, bold: bool, t: &Theme) -> Color32 {
    match c {
        Color::Spec(c) => Color32::from_rgb(c.r, c.g, c.b),
        Color::Indexed(i) => indexed(i, t.dark),
        Color::Named(NamedColor::Background) => t.palette.base,
        Color::Named(n) => match n as usize {
            i @ 0..8 => indexed(i as u8 + if bold { 8 } else { 0 }, t.dark),
            i @ 8..16 => indexed(i as u8, t.dark),
            i @ 259..267 => indexed((i - 259) as u8, t.dark).lerp_to_gamma(t.palette.base, 0.35),
            _ => t.palette.text,
        },
    }
}

/// Aynı biçimli, yan yana karakterler.
struct Run {
    col: usize,
    row: usize,
    text: String,
    fg: Color32,
    bg: Color32,
    flags: Flags,
    /// Kapladığı sütun sayısı.
    cols: usize,
}

/// Ekranın yerleşimi; koordinatları hücreye çevirir.
#[derive(Clone, Copy)]
struct Cells {
    rect: Rect,
    w: f32,
    h: f32,
    size: Size,
}

impl Cells {
    /// Sütun, görünen satır ve hücrenin hangi yarısı olduğu.
    fn at(&self, p: Pos2) -> (usize, usize, Side) {
        let x = ((p.x - self.rect.left()) / self.w).max(0.0);
        let y = ((p.y - self.rect.top()) / self.h).max(0.0);
        let last = usize::from(self.size.cols) - 1;
        let side = if x.fract() < 0.5 && x as usize <= last {
            Side::Left
        } else {
            Side::Right
        };
        let row = (y as usize).min(usize::from(self.size.rows) - 1);
        ((x as usize).min(last), row, side)
    }
    fn min(&self, col: usize, row: usize) -> Pos2 {
        self.rect.min + vec2(col as f32 * self.w, row as f32 * self.h)
    }
}

impl App {
    /// Kapanan kabukların sekmelerini kaldırır.
    pub fn reap_terminals(&mut self) {
        let mut i = 0;
        while let Some(s) = self.terminals.list.get(i) {
            if !s.ended() || s.keeps_result() {
                i += 1;
                continue;
            }
            // Açılır açılmaz kapanan program bir şey gösteremeden kaybolur.
            let code = s.exit_code().unwrap_or(0);
            if code != 0 && s.file.is_none() && s.started.elapsed().as_secs() < 3 {
                let text = crate::i18n::fill(self.t(T::TerminalEnded), &[&s.name, &code.to_string()]);
                self.toasts.error(text);
            }
            self.close_terminal(i);
        }
    }

    pub fn close_terminal(&mut self, i: usize) {
        let t = &mut self.terminals;
        t.list.remove(i);
        if i < t.active || t.active == t.list.len() {
            t.active = t.active.saturating_sub(1);
        }
        if t.list.is_empty() {
            self.hide_terminals();
        }
    }

    pub fn hide_terminals(&mut self) {
        self.terminals.open = false;
        self.terminals.focus = false;
        // Odak başka bir yerdeyse orada kalır.
        self.focus_editor |= self.terminals.focused;
        self.terminals.focused = false;
        for s in &self.terminals.list {
            s.set_visible(false);
        }
    }

    pub(super) fn terminal_panel(&mut self, ui: &mut Ui) {
        self.terminal_tabs(ui);
        if !self.terminals.open {
            return;
        }
        let modal = self.has_modal();
        let font = FontId::monospace(self.settings.editor_font_size());
        let t = &mut self.terminals;
        for (i, s) in t.list.iter().enumerate() {
            s.set_visible(i == t.active);
        }
        let Some(s) = t.list.get_mut(t.active) else {
            // Yeniden başlayan program beklenirken panel küçülmesin.
            ui.allocate_space(ui.available_size());
            return;
        };
        let want = !modal && std::mem::take(&mut t.focus);
        let shown = show(ui, s, font, want);
        t.focused = shown.focused;
        t.size = shown.size;
        if shown.focused && s.ended() {
            // Kabuk Ctrl+C ile kapandı; sonuç okunduktan sonra bir tuş sekmeyi kapatır.
            let key = |e: &Event| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Key {
                            key: Key::Enter | Key::Escape,
                            pressed: true,
                            ..
                        }
                )
            };
            if ui.input(|i| i.events.iter().any(key)) {
                let i = t.active;
                self.close_terminal(i);
                return;
            }
        }
        if shown.focused {
            self.editor_focused = ui.memory(|m| m.focused());
        }
        let mut jobs = shown.jobs;
        let lang = self.lang;
        shown.response.context_menu(|ui| {
            theme::menu_style(ui.style_mut());
            ui.set_min_width(170.0);
            let s = &self.terminals.list[self.terminals.active];
            let selected = s.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty());
            if ui
                .add_enabled(selected, egui::Button::new(lang.t(T::Copy)))
                .clicked()
            {
                jobs.extend(s.take_selection().map(Clipboard::Copy));
            }
            if ui.button(lang.t(T::Paste)).clicked() {
                jobs.push(Clipboard::Paste);
            }
            ui.separator();
            if ui.button(lang.t(T::NewTerminal)).clicked() {
                self.queue.push(Cmd::NewTerminal);
            }
        });
        for job in jobs {
            match job {
                Clipboard::Copy(text) => ui.ctx().copy_text(text),
                Clipboard::Paste => match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    Ok(text) => self.terminals.list[self.terminals.active].paste(&text),
                    Err(arboard::Error::ContentNotAvailable) => {}
                    Err(e) => self.toasts.error(e.to_string()),
                },
            }
            self.terminals.focus = true;
        }
    }

    fn terminal_tabs(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let (mut close, mut hide) = (None, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let room = ui.available_width() - 3.0 * 28.0;
            let n = self.terminals.list.len().max(1);
            let width = (room / n as f32 - 2.0).clamp(46.0, TAB);
            for i in 0..self.terminals.list.len() {
                let s = &self.terminals.list[i];
                let folder = s.dir.file_name().map(|n| n.to_string_lossy().into_owned());
                let folder = folder.filter(|_| s.file.is_none());
                let name = folder.map_or_else(|| s.name.clone(), |f| format!("{} - {f}", s.name));
                let on = i == self.terminals.active;
                let (rect, r) = ui.allocate_exact_size(vec2(width, HEAD - 4.0), Sense::click());
                let label = format!("{}: {name}", self.t(T::PageTerminal));
                r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, &label));
                if on || r.hovered() {
                    ui.painter()
                        .rect_filled(rect, 4.0, if on { p.pressed } else { p.hover });
                }
                let color = if on { p.text } else { p.weak };
                let at = rect.left_center() + vec2(8.0, 0.0);
                text_in(ui, at, width - 32.0, &name, 12.5, color);
                let x = Rect::from_center_size(rect.right_center() - vec2(12.0, 0.0), vec2(18.0, 18.0));
                let xr = ui.interact(x, r.id.with("close"), Sense::click());
                icon_at(ui, x, &xr, Icon::Close, self.t(T::CloseTerminal));
                let s = &self.terminals.list[i];
                let hint = s.file.as_ref().unwrap_or(&s.dir).display().to_string();
                if xr.clicked() || r.middle_clicked() {
                    close = Some(i);
                } else if r.on_hover_text(hint).clicked() {
                    self.terminals.active = i;
                    self.terminals.focus = true;
                }
            }
            if icon_button(ui, Icon::Plus, self.t(T::NewTerminal)).clicked() {
                self.queue.push(Cmd::NewTerminal);
            }
            if icon_button(ui, Icon::Down, self.t(T::PickTerminal)).clicked() {
                self.queue.push(Cmd::PickTerminal);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hide = icon_button(ui, Icon::Close, self.t(T::HideTerminal)).clicked();
            });
        });
        if let Some(i) = close {
            self.close_terminal(i);
        }
        if hide {
            self.terminals.focused = true;
            self.hide_terminals();
        }
    }
}

struct Shown {
    focused: bool,
    size: Size,
    jobs: Vec<Clipboard>,
    response: Response,
}

fn show(ui: &mut Ui, s: &mut Session, font: FontId, want: bool) -> Shown {
    let theme = theme::current(ui);
    let p = &theme.palette;
    let (full, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let ppp = ui.pixels_per_point();
    let (w, h) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let (w, h) = (w.max(1.0), (h * ppp).ceil().max(1.0) / ppp);
    let area = Rect::from_min_max(full.min + vec2(PAD, 3.0), full.max - vec2(BAR + 2.0, 2.0));
    let count = |room: f32, one: f32, least: u16| ((room / one).max(0.0) as u16).clamp(least, 1000);
    let cells = Cells {
        rect: area,
        w,
        h,
        size: Size {
            cols: count(area.width(), w, 10),
            rows: count(area.height(), h, 2),
        },
    };
    s.resize(cells.size);
    ui.painter().rect_filled(full, 0.0, p.base);

    let id = Id::unique("terminal");
    let body = Rect::from_min_max(full.min, pos2(full.right() - BAR, full.bottom()));
    let r = ui.interact(body, id, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Terminal, true, &s.name));
    let pressed = r.contains_pointer() && ui.input(|i| i.pointer.any_pressed());
    let focused = ui.memory_mut(|m| {
        if want || pressed {
            m.request_focus(id);
        }
        let filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        m.set_focus_lock_filter(id, filter);
        m.has_focus(id)
    });
    let mut jobs = vec![];
    if focused {
        let events = ui.input(|i| i.events.clone());
        jobs = s.feed(&events);
    }
    mouse(ui, s, &r, &cells);
    scroll_bar(
        ui,
        s,
        &cells,
        Rect::from_min_max(pos2(body.right(), full.top()), full.max),
    );
    paint(ui, s, &cells, &font, theme, focused);
    if r.hovered() {
        ui.set_cursor_icon(CursorIcon::Text);
    }
    Shown {
        focused,
        size: cells.size,
        jobs,
        response: r,
    }
}

fn paint(ui: &Ui, s: &Session, cells: &Cells, font: &FontId, theme: &Theme, focused: bool) {
    let p = &theme.palette;
    let g = ui.painter().with_clip_rect(cells.rect.expand(3.0));
    let mut runs: Vec<Run> = vec![];
    let term = s.term.lock();
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let block = focused && content.cursor.shape == CursorShape::Block;
    for c in content.display_iter {
        let row = (c.point.line.0 + offset) as usize;
        let col = c.point.column.0;
        if row >= usize::from(cells.size.rows)
            || c.flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let mut fg = color(c.fg, c.flags.contains(Flags::BOLD), theme);
        let mut bg = color(c.bg, false, theme);
        if c.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if c.flags.contains(Flags::DIM) {
            fg = fg.lerp_to_gamma(bg, 0.35);
        }
        if content.selection.is_some_and(|r| r.contains(c.point)) {
            bg = p.selection;
        }
        if block && content.cursor.point == c.point {
            (fg, bg) = (p.base, p.accent);
        }
        let hidden = c.flags.contains(Flags::HIDDEN);
        let ch = if hidden || c.c.is_control() { ' ' } else { c.c };
        let flags = c.flags & (Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
        let wide = if c.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        let marks = c.zerowidth().unwrap_or_default();
        // Başka yazı tipinden gelen karakterin genişliği farklıdır; kendi hücresinde durur.
        let plain = ch.is_ascii() && marks.is_empty();
        if plain
            && let Some(l) = runs.last_mut()
            && (l.row, l.col + l.cols, l.fg, l.bg, l.flags) == (row, col, fg, bg, flags)
            && l.text.is_ascii()
        {
            l.text.push(ch);
            l.cols += 1;
            continue;
        }
        runs.push(Run {
            col,
            row,
            text: std::iter::once(ch).chain(marks.iter().copied()).collect(),
            fg,
            bg,
            flags,
            cols: wide,
        });
    }
    let cursor = content.cursor;
    drop(term);
    for r in &runs {
        if r.bg != p.base {
            let to = cells.min(r.col + r.cols, r.row + 1);
            g.rect_filled(Rect::from_min_max(cells.min(r.col, r.row), to), 0.0, r.bg);
        }
    }
    for r in &runs {
        if r.flags.is_empty() && r.text.bytes().all(|b| b == b' ') {
            continue;
        }
        let fg = readable(r.fg, r.bg, 4.0);
        let line = Stroke::new(1.0, fg);
        let on = |f: Flags| if r.flags.intersects(f) { line } else { Stroke::NONE };
        let format = TextFormat {
            font_id: font.clone(),
            color: fg,
            italics: r.flags.contains(Flags::ITALIC),
            underline: on(Flags::ALL_UNDERLINES),
            strikethrough: on(Flags::STRIKEOUT),
            ..TextFormat::default()
        };
        let mut job = LayoutJob::single_section(r.text.clone(), format);
        job.wrap.max_width = f32::INFINITY;
        g.galley(cells.min(r.col, r.row), g.layout_job(job), fg);
    }
    let row = cursor.point.line.0 + offset;
    if row < 0 || row >= i32::from(cells.size.rows) {
        return;
    }
    let min = cells.min(cursor.point.column.0, row as usize);
    let cell = Rect::from_min_size(min, vec2(cells.w, cells.h));
    match cursor.shape {
        CursorShape::Hidden => {}
        CursorShape::Block if focused => {}
        CursorShape::Beam if focused => {
            g.rect_filled(Rect::from_min_size(min, vec2(2.0, cells.h)), 0.0, p.accent);
        }
        CursorShape::Underline if focused => {
            let line = Rect::from_min_max(pos2(min.x, cell.bottom() - 2.0), cell.max);
            g.rect_filled(line, 0.0, p.accent);
        }
        _ => {
            g.rect_stroke(cell, 0.0, Stroke::new(1.0, p.weak), StrokeKind::Inside);
        }
    }
    if focused {
        ui.output_mut(|o| {
            o.mutable_text_under_cursor = true;
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: cells.rect,
                cursor_rect: cell,
                should_interrupt_composition: false,
            });
        });
    }
}

fn mouse(ui: &Ui, s: &mut Session, r: &Response, cells: &Cells) {
    let mode = *s.term.lock().mode();
    let (pos, shift) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers.shift));
    let Some(pos) = pos else { return };
    let (col, row, side) = cells.at(pos);
    // Fareyi isteyen program (ör. vim) olayları alır; Shift ile yine metin seçilir.
    let reports = mode.intersects(TermMode::MOUSE_MODE) && !shift;
    if r.contains_pointer() {
        let lines = wheel(ui, s, cells);
        if lines != 0 {
            let up = lines > 0;
            let times = lines.unsigned_abs() as usize;
            if reports {
                let code = if up { 64 } else { 65 };
                s.write(report(mode, code, col, row, true).repeat(times));
            } else if mode.contains(TermMode::ALT_SCREEN) {
                let key = if up { "\x1bOA" } else { "\x1bOB" };
                s.write(key.repeat(times));
            } else {
                s.term.lock().scroll_display(Scroll::Delta(lines));
            }
        }
    }
    if reports {
        let down = [
            (PointerButton::Primary, 0),
            (PointerButton::Middle, 1),
            (PointerButton::Secondary, 2),
        ];
        let held = ui.input(|i| down.iter().find(|b| i.pointer.button_down(b.0)).map(|b| b.1));
        match (held, s.reported) {
            (Some(b), None) if r.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) => {
                s.write(report(mode, b, col, row, true));
                s.reported = Some((b, col, row));
            }
            (Some(_), Some((b, c, y))) if (c, y) != (col, row) => {
                if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                    s.write(report(mode, b + 32, col, row, true));
                }
                s.reported = Some((b, col, row));
            }
            (None, Some((b, ..))) => {
                s.write(report(mode, b, col, row, false));
                s.reported = None;
            }
            _ => {}
        }
        return;
    }
    let (pressed, held, now) = ui.input(|i| {
        let p = &i.pointer;
        (p.primary_pressed(), p.primary_down(), i.time)
    });
    let pressed = pressed && r.contains_pointer();
    if pressed {
        // Aynı yere art arda basış: sözcük, sonra satır seçilir.
        let (time, place, count) = s.clicks;
        let again = now - time < 0.4 && place == (col, row);
        s.clicks = (now, (col, row), if again { count % 3 + 1 } else { 1 });
    }
    let kind = match s.clicks.2 {
        2 => SelectionType::Semantic,
        3 => SelectionType::Lines,
        _ => SelectionType::Simple,
    };
    let mut t = s.term.lock();
    let point = |t: &alacritty_terminal::Term<_>| {
        let offset = t.grid().display_offset() as i32;
        Point::new(Line(row as i32 - offset), Column(col))
    };
    if pressed {
        let at = point(&t);
        if !shift || t.selection.is_none() {
            t.selection = Some(Selection::new(kind, at, side));
        } else if let Some(sel) = &mut t.selection {
            sel.update(at, side);
        }
    } else if held && r.is_pointer_button_down_on() {
        // Kenardan taşan sürükleme geçmişe doğru seçer.
        let over = if pos.y < cells.rect.top() {
            1
        } else if pos.y > cells.rect.bottom() {
            -1
        } else {
            0
        };
        if over != 0 {
            t.scroll_display(Scroll::Delta(over));
            ui.request_repaint();
        }
        let at = point(&t);
        if let Some(sel) = &mut t.selection {
            sel.update(at, side);
        }
    }
}

/// Tekerleğin çevirdiği tam satır sayısı; yukarısı artıdır.
fn wheel(ui: &Ui, s: &mut Session, cells: &Cells) -> i32 {
    let mut lines = 0.0;
    ui.input(|i| {
        for e in &i.events {
            if let Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = e
                && !modifiers.command
            {
                lines += match unit {
                    MouseWheelUnit::Line => delta.y * 3.0,
                    MouseWheelUnit::Page => delta.y * f32::from(cells.size.rows),
                    MouseWheelUnit::Point => delta.y / cells.h,
                };
            }
        }
    });
    s.wheel += lines;
    let whole = s.wheel.trunc();
    s.wheel -= whole;
    whole as i32
}

/// Fare olayının programa gönderilen yazımı.
fn report(mode: TermMode, button: u8, col: usize, row: usize, down: bool) -> Vec<u8> {
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if down { 'M' } else { 'm' };
        return format!("\x1b[<{button};{};{}{end}", col + 1, row + 1).into_bytes();
    }
    let button = if down { button } else { 3 };
    let place = |v: usize| 33 + v.min(222) as u8;
    vec![0x1b, b'[', b'M', 32 + button, place(col), place(row)]
}

fn scroll_bar(ui: &Ui, s: &Session, cells: &Cells, rect: Rect) {
    let p = theme::of(ui);
    let mut t = s.term.lock();
    let (history, rows) = (t.grid().history_size(), usize::from(cells.size.rows));
    if history == 0 {
        return;
    }
    let r = ui.interact(rect, Id::unique("terminal_bar"), Sense::click_and_drag());
    let tall = (rect.height() * rows as f32 / (history + rows) as f32).max(24.0);
    let room = (rect.height() - tall).max(1.0);
    if (r.dragged() || r.is_pointer_button_down_on())
        && let Some(at) = r.interact_pointer_pos()
    {
        let k = ((at.y - rect.top() - tall / 2.0) / room).clamp(0.0, 1.0);
        let want = ((1.0 - k) * history as f32).round() as i32;
        let now = t.grid().display_offset() as i32;
        t.scroll_display(Scroll::Delta(want - now));
    }
    let k = 1.0 - t.grid().display_offset() as f32 / history as f32;
    let top = rect.top() + k * room;
    let thumb = Rect::from_min_size(pos2(rect.left() + 2.0, top), vec2(BAR - 4.0, tall));
    let on = r.hovered() || r.dragged();
    ui.painter()
        .rect_filled(thumb, 3.0, if on { p.weak } else { p.pressed });
}
