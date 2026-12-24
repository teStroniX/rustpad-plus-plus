//! Bir karenin akışı: alanlar, odak, girdi, kaydırma, yerleşim, çizim.
use crate::layout::Request;
use crate::levels::{self, Level, level};
use crate::metrics::Metrics;
use crate::paint::{Canvas, Painted, colors};
use crate::scroll::line_pos;
use crate::state::{Reveal, visible_ranges};
use crate::{EditorOptions, EditorResponse, EditorTheme, EditorView, minimap, nav, scrollbar};
use egui::accesskit::Role;
use egui::{CursorIcon, Event, EventFilter, Id, MouseWheelUnit, Rect, Sense, WidgetInfo, pos2, vec2};
use rp_syntax::Highlighter;
use rp_text::{Buffer, Selection, Snapshot};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Kare başına renklendirme süresi.
const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(4);

struct Areas {
    gutter: Rect,
    text: Rect,
    vbar: Rect,
    hbar: Option<Rect>,
    map: Option<Rect>,
}

impl EditorView {
    fn areas(&self, rect: Rect, gutter: f32, o: &EditorOptions) -> Areas {
        let bar = scrollbar::SIZE;
        let vbar = Rect::from_min_max(pos2((rect.right() - bar).max(rect.left()), rect.top()), rect.max);
        let map_w = if o.minimap && rect.width() > 4.0 * minimap::WIDTH {
            minimap::WIDTH
        } else {
            0.0
        };
        let right = vbar.left() - map_w;
        let left = (rect.left() + gutter).min(right);
        let over = !o.word_wrap && self.state.content_w > (right - left) as f64 + 1.0;
        let bottom = if over {
            (rect.bottom() - bar).max(rect.top())
        } else {
            rect.bottom()
        };
        Areas {
            gutter: Rect::from_min_max(rect.min, pos2(left, rect.bottom())),
            text: Rect::from_min_max(pos2(left, rect.top()), pos2(right, bottom)),
            vbar,
            hbar: over.then(|| Rect::from_min_max(pos2(left, bottom), pos2(right, rect.bottom()))),
            map: (map_w > 0.0)
                .then(|| Rect::from_min_max(pos2(right, rect.top()), pos2(vbar.left(), rect.bottom()))),
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        buffer: &mut Buffer,
        hl: &mut Highlighter,
        t: &EditorTheme,
        o: &EditorOptions,
    ) -> EditorResponse {
        let ctx = ui.ctx().clone();
        let (_, rect) = ui.allocate_space(ui.available_size().max(vec2(60.0, 20.0)));
        let m = self.caches.metrics(&ctx, o);
        self.state.eol = Some(o.eol);
        self.state.tab = m.tab;
        self.state.rejected = false;
        self.state.typed = false;
        self.caches.begin_frame(&m);
        let mut s = buffer.snapshot();
        self.sync(&s);

        let a = self.areas(rect, self.gutter_width(&m, o, nav::known_lines(&s)), o);
        self.resize(&s, &m, a.text, o);
        let id = self.state.id.egui();
        // Yatay kaydırma çubuğu dışarıda kalır; fare orada metne dokunmaz.
        let content = a.gutter.union(a.text).with_max_y(a.text.bottom());
        let main = ui.interact(content, id, Sense::click_and_drag());
        let focused = self.focus(ui, &main);

        // Fare önce işlenir: konumlar kullanıcının gördüğü son kareye göredir.
        let over = main.contains_pointer() && ui.is_enabled();
        self.mouse(ui, &s, &m, a.text, over);
        let mut changed = false;
        if focused && ui.is_enabled() {
            changed = self.keyboard(ui, &m, buffer, hl, o);
            s = buffer.snapshot();
            self.sync(&s);
        }
        let zoom_steps = self.wheel(ui, &s, &m, rect);

        if let Some(line) = self.state.pending_line
            && (s.index_ready() || line < nav::known_lines(&s))
        {
            let line = line.min(nav::known_lines(&s) - 1);
            self.set_selections(vec![Selection::caret(nav::line_range(&s, line).start)]);
            self.state.reveal = Some(Reveal::Center);
        }
        if self.state.reveal.is_some() {
            self.unfold_carets(&s);
        }
        self.reveal_now(&s, &m);
        self.clamp_scroll(&s, &m);
        let more = self.lay_out(&ctx, &s, &m, a.text, hl, t, o);

        self.paint(ui, &s, &m, &a, focused, t, o);
        self.bars(ui, &s, &m, &a, t);
        if over && let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
            ui.set_cursor_icon(if self.fold_at(p).is_some() || self.change_at(p).is_some() {
                CursorIcon::PointingHand
            } else if p.x < a.text.left() {
                CursorIcon::Default
            } else {
                CursorIcon::Text
            });
        }
        // Bitmeyen işler sonraki karede sürer.
        if more || self.caches.columns.starved || self.state.reveal.is_some() {
            ctx.request_repaint();
        } else if self.state.pending_line.is_some() || !s.index_ready() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        self.accessibility(&main, &s, o);
        EditorResponse {
            changed,
            focused,
            zoom_steps,
            rejected: self.state.rejected,
            typed: self.state.typed,
            change: self.state.mouse.change.take(),
            response: Some(main),
        }
    }

    /// Alan veya kaydırma kipi değiştiyse konumları uyarlar.
    fn resize(&mut self, s: &Snapshot, m: &Metrics, text: Rect, o: &EditorOptions) {
        if o.stick_to_end && self.state.view.y != text.height() && self.at_end() {
            self.scroll_to_end();
        }
        self.state.view = text.size();
        let wrap = o
            .word_wrap
            .then(|| (text.width() as f64 - m.cell).max(m.cell * 4.0));
        if self.state.wrap != wrap {
            self.state.wrap = wrap;
            self.state.goals.clear();
            self.state.scroll.x = 0.0;
            self.state.content_w = 0.0;
            // Üstteki metin yerinde kalır.
            let top = self.state.scroll.top;
            self.state.scroll.top = self.caches.geo(s, m, wrap).shown_row_at(top).r.start;
        }
    }

    /// Odak kimsede değilse son etkin editör geri alır.
    fn focus(&mut self, ui: &egui::Ui, main: &egui::Response) -> bool {
        let ctx = ui.ctx();
        let id = main.id;
        let pass = ctx.cumulative_pass_nr();
        let active_key = Id::unique("rp-editor-active");
        let seen = |id: Id| id.with("seen");
        let active = ctx.data(|d| d.get_temp::<Id>(active_key));
        let alive = active.is_some_and(|a| {
            ctx.data(|d| d.get_temp::<u64>(seen(a)))
                .is_some_and(|p| p + 1 >= pass)
        });
        ctx.data_mut(|d| d.insert_temp(seen(id), pass));
        let clicked =
            main.contains_pointer() && ui.input(|i| i.pointer.any_pressed() && !i.pointer.middle_down());
        let layer = ui.layer_id();
        let focused = ctx.memory_mut(|mem| {
            let idle =
                mem.focused().is_none() && (!alive || active == Some(id)) && mem.allows_interaction(layer);
            if ui.is_enabled() && (clicked || idle || std::mem::take(&mut self.state.want_focus)) {
                mem.request_focus(id);
            }
            let filter = EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            mem.set_focus_lock_filter(id, filter);
            mem.has_focus(id)
        });
        if focused {
            ctx.data_mut(|d| d.insert_temp(active_key, id));
        } else {
            self.state.ime = None;
            self.state.blink = None;
        }
        focused
    }

    fn wheel(&mut self, ui: &egui::Ui, s: &Snapshot, m: &Metrics, rect: Rect) -> i32 {
        if !ui.rect_contains_pointer(rect) || !ui.is_enabled() {
            return 0;
        }
        let (delta, zoom) = ui.input_mut(|i| {
            let mut zoom = 0.0;
            for e in &i.events {
                if let Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } = e
                    && (modifiers.ctrl || modifiers.command)
                {
                    zoom += delta.y / if *unit == MouseWheelUnit::Point { 50.0 } else { 1.0 };
                }
            }
            (std::mem::take(&mut i.smooth_scroll_delta), zoom)
        });
        if delta != egui::Vec2::ZERO {
            self.state.reveal = None;
            if self.state.wrap.is_none() {
                let max = (self.state.content_w - self.state.view.x as f64).max(0.0);
                self.state.scroll.x = (self.state.scroll.x - delta.x as f64).clamp(0.0, max);
            }
            if delta.y != 0.0 {
                self.scroll_rows(s, m, -(delta.y / m.row_h) as f64);
            }
        }
        self.state.zoom += zoom;
        let steps = self.state.zoom.trunc();
        self.state.zoom -= steps;
        steps as i32
    }

    /// Görünen satırları yerleştirir; renklendirme bitmediyse `true`.
    #[expect(clippy::too_many_arguments)]
    fn lay_out(
        &mut self,
        ctx: &egui::Context,
        s: &Snapshot,
        m: &Arc<Metrics>,
        text: Rect,
        hl: &mut Highlighter,
        t: &EditorTheme,
        o: &EditorOptions,
    ) -> bool {
        let sc = self.state.scroll;
        let aligned = self.aligned();
        let mut g = self.caches.geo(s, m, self.state.wrap);
        let mut row = g.shown_row_at(sc.top);
        // Satırlar tam piksele oturur.
        let mut y = ((text.top() as f64 - sc.frac * m.row_h as f64) * m.ppp as f64).round() as f32 / m.ppp;
        let mut list = vec![];
        // Görünüm bütünüyle boşluktaysa bile ilk satır bulunur.
        let mut at_end = false;
        while y < text.bottom() || list.is_empty() {
            let slice = g.slice(&row, sc.x, text.width() as f64);
            list.push((row.clone(), y, slice));
            y += m.row_h;
            match g.next_row(&row) {
                Some(r) => {
                    row = r;
                    if let Some(d) = &aligned {
                        y += d.gap_at(row.line) as f32 * m.row_h;
                    }
                }
                None => {
                    at_end = y <= text.bottom() + 1.0;
                    break;
                }
            }
        }
        self.caches.frame.at_end = at_end;
        // Aradaki satırlar gizli olabilir; yalnızca bitişik görünenler birlikte renklendirilir.
        let mut runs: Vec<Range<usize>> = vec![];
        for (row, ..) in &list {
            match runs.last_mut() {
                Some(r) if row.line <= r.end => r.end = r.end.max(row.line + 1),
                _ => runs.push(row.line..row.line + 1),
            }
        }
        let (started, mut more) = (Instant::now(), false);
        let mut spans = vec![];
        // Süzülen satırlar dağınıktır; her biri için uzaktan okumaya değmez.
        for r in runs.iter().filter(|_| self.filter.is_none()) {
            let left = HIGHLIGHT_BUDGET.saturating_sub(started.elapsed());
            let (part, pending) = hl.highlight(s, r.clone(), left);
            spans.push(part);
            more |= pending;
        }
        let spans_of = |line: usize| {
            let i = runs.partition_point(|r| r.end <= line);
            let part = spans.get(i)?.get(line - runs[i].start)?;
            Some(part.as_slice())
        };
        let mut widest = 0.0f64;
        let mut rows = Vec::with_capacity(list.len());
        for (row, y, slice) in list {
            let base = row.lr.start;
            let line = spans_of(row.line).unwrap_or_default();
            let slice_colors = slice.r.start - base..slice.r.end - base;
            let level = o
                .log_levels
                .then(|| level(&s.read(base..row.lr.end.min(base + levels::HEAD))))
                .flatten();
            let colors = match level {
                Some(Level::Error) => vec![(slice_colors.len(), t.levels[0])],
                Some(Level::Warn) => vec![(slice_colors.len(), t.levels[1])],
                Some(Level::Debug) => vec![(slice_colors.len(), t.levels[2])],
                _ => colors(line, slice_colors, t),
            };
            let q = Request {
                bytes: s.read(slice.r.clone()),
                colors,
                special: t.whitespace,
                col: slice.col,
                grid: slice.grid,
            };
            self.caches.stats.laid_bytes += q.bytes.len();
            let layout = self.caches.layouts.get(ctx, m, q);
            widest = widest.max(if slice.r == row.r {
                layout.width() as f64
            } else {
                self.caches.columns.total(&row.r) as f64 * m.cell
            });
            rows.push(Painted {
                row,
                y,
                x: slice.x,
                start: slice.r.start,
                layout,
            });
        }
        self.caches.stats.rows = rows.len();
        // Yatay genişlik görülen en uzun satırdır; içerik değişince yeniden ölçülür.
        let kept = if self.caches.frame.revision == Some(s.revision()) {
            self.state.content_w
        } else {
            0.0
        };
        let used = if sc.x > 0.0 {
            sc.x + text.width() as f64
        } else {
            0.0
        };
        let w = (widest + 6.0 * m.cell).max(kept).max(used);
        let had_bar = self.state.content_w > text.width() as f64 + 1.0;
        if self.state.wrap.is_none() && had_bar != (w > text.width() as f64 + 1.0) {
            ctx.request_repaint();
        }
        self.state.content_w = w;
        self.caches.frame.revision = Some(s.revision());
        let slices = rows
            .iter()
            .map(|p| (p.start..p.start + p.layout.len(), p.row.lr.clone()));
        self.caches.frame.visible = visible_ranges(s, slices);
        self.caches.frame.rows = rows;
        self.caches.frame.text_left = text.left();
        self.caches.frame.scroll_x = sc.x;
        more
    }

    #[expect(clippy::too_many_arguments)]
    fn paint(
        &mut self,
        ui: &egui::Ui,
        s: &Snapshot,
        m: &Metrics,
        a: &Areas,
        focused: bool,
        t: &EditorTheme,
        o: &EditorOptions,
    ) {
        let primary = self.primary();
        let active = nav::line_at(s, primary.head).0;
        let pair = primary
            .is_empty()
            .then(|| self.caches.brackets.get(s, primary.head))
            .flatten();
        if o.indent_guides {
            self.update_guides(s, m.tab, active);
        }
        let c = Canvas {
            // Sıfırıncı sütundaki imleç kırpılmasın.
            p: ui.painter_at(a.text.expand2(vec2(1.0, 0.0))),
            text: a.text,
            m,
            t,
            scroll_x: self.state.scroll.x,
            caret: o.caret_width.max(1.0),
        };
        c.p.rect_filled(a.text, 0.0, t.background);
        let diff = self.diff.clone();
        let rows = &self.caches.frame.rows;
        if let Some(d) = self.aligned() {
            c.gaps(rows, &d);
        }
        for r in rows {
            let line = Rect::from_x_y_ranges(a.text.x_range(), r.y..=r.y + m.row_h);
            if let Some(k) = diff.as_ref().and_then(|d| d.kind_of(r.row.line)) {
                c.p.rect_filled(line, 0.0, t.diff.line(k));
            } else if o.highlight_line && r.row.line == active {
                c.p.rect_filled(line, 0.0, t.current_line);
            }
            if let Some(d) = &diff {
                for w in d.inner_of(r.row.line) {
                    c.inner(r, w);
                }
            }
            c.selections(r, &self.selections);
            c.matches(r, &self.matches, self.active_match);
            if let Some((p, q)) = pair {
                c.bracket(r, p);
                c.bracket(r, q);
            }
        }
        if o.indent_guides {
            c.guides(rows, s, &self.caches.guides);
        }
        c.ruler(o.ruler);
        for r in rows {
            c.text(r);
            c.marks(r, o.show_whitespace, s);
        }
        let folded = rows
            .iter()
            .filter(|r| r.row.is_last() && self.is_folded(&r.row.lr));
        let dots: Vec<_> = folded.map(|r| (c.dots(r), r.row.line)).collect();
        // Pencere odakta değilken imleç yanıp sönmez, yeniden çizim istenmez.
        if focused && ui.input(|i| i.focused) {
            let caret = rows.iter().find_map(|r| c.caret_rect(r, primary.head));
            let mut ime_rect = caret;
            if let (Some(rect), Some(text)) = (caret, &self.state.ime) {
                let end = c.preedit(rect, text);
                c.p.rect_filled(end, 0.0, t.caret);
                ime_rect = Some(end);
            } else if !o.caret_blink || blink_on(ui, &mut self.state.blink) {
                rows.iter()
                    .for_each(|r| c.carets(r, &self.selections, self.state.overwrite));
            }
            if let Some(cursor) = ime_rect.filter(|_| !o.read_only) {
                let to_global = ui
                    .ctx()
                    .layer_transform_to_global(ui.layer_id())
                    .unwrap_or_default();
                ui.output_mut(|out| {
                    out.mutable_text_under_cursor = true;
                    out.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Normal,
                        rect: to_global * a.text,
                        cursor_rect: to_global * cursor,
                        should_interrupt_composition: false,
                    });
                });
            }
        }
        self.caches.frame.dots = dots;
        self.paint_gutter(ui, s, a.gutter, m, t, o, active);
    }

    fn bars(&mut self, ui: &egui::Ui, s: &Snapshot, m: &Metrics, a: &Areas, t: &EditorTheme) {
        let (frac, v) = (self.state.scroll.frac, self.rows_in_view(m));
        let wrapped = self.state.wrap.is_some();
        let rows = &self.caches.frame.rows;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return;
        };
        let aligned = self.aligned();
        let map = self.row_map();
        let pos = match &aligned {
            Some(_) => first.row.line as f64 + frac.clamp(0.0, 1.0),
            None => line_pos(wrapped, map.row_of(first.row.line), &first.row, frac),
        };
        let page = if aligned.is_some() {
            // Görünen belge satırları; boşluklar sayılmaz.
            let shown = rows.iter().filter(|r| r.y < a.text.bottom()).count() as f64;
            shown.max(1.0)
        } else if !wrapped {
            v
        } else {
            let part = (v + frac - (rows.len() - 1) as f64).clamp(0.0, 1.0);
            let end = line_pos(wrapped, map.row_of(last.row.line), &last.row, part);
            // Boş son satırın yüksekliği de sayılır.
            let end = if last.row.lr.is_empty() || part < 1.0 {
                end
            } else {
                end.ceil()
            };
            (end - pos).max(1e-9)
        };
        let page = if aligned.is_none() && rows.len() as f64 + 1e-6 < v {
            page.max(map.rows(nav::known_lines(s)) as f64)
        } else {
            page
        };
        match aligned {
            Some(d) => self.vertical_bar(ui, s, m, a.vbar, self.top_row(s, &d), v, t),
            None => self.vertical_bar(ui, s, m, a.vbar, pos, page, t),
        }
        if let Some(r) = a.map {
            self.minimap(ui, s, m, r, pos, page, t);
        }
        if let Some(r) = a.hbar {
            self.horizontal_bar(ui, r, t);
        }
    }

    /// Ekran okuyucuya yalnızca etkin satırın başı verilir; belgenin tamamı aktarılmaz.
    fn accessibility(&self, main: &egui::Response, s: &Snapshot, o: &EditorOptions) {
        let (line, r) = nav::line_at(s, self.primary().head);
        main.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, "Editor"));
        main.ctx.accesskit_node_builder(main.id, |n| {
            let end = nav::floor(s, &r, r.end.min(r.start + 512));
            n.set_role(Role::MultilineTextInput);
            n.set_value(String::from_utf8_lossy(&s.read(r.start..end)).into_owned());
            n.set_description((line + 1).to_string());
            if o.read_only {
                n.set_read_only();
            }
        });
    }
}

/// İmleç görünür mü? Yalnızca bir sonraki geçiş için yeniden çizim ister.
fn blink_on(ui: &egui::Ui, from: &mut Option<f64>) -> bool {
    let v = &ui.visuals().text_cursor;
    if !v.blink {
        return true;
    }
    let now = ui.input(|i| i.time);
    let t = now - *from.get_or_insert(now);
    let (on, total) = (v.on_duration as f64, (v.on_duration + v.off_duration) as f64);
    let at = t % total;
    ui.ctx()
        .request_repaint_after_secs((if at < on { on - at } else { total - at }) as f32);
    at < on
}
