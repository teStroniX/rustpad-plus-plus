//! Kenar panelinde belgenin ana hattı.
use super::widgets::{row, text_in};
use crate::app::App;
use crate::fuzzy;
use crate::i18n::T;
use crate::outline::{Status, at_line};
use crate::theme;
use egui::{Align2, FontId, ScrollArea, TextEdit, Ui, pos2};
use rp_syntax::{SymbolKind, TokenKind};

const ROW: f32 = 22.0;

fn sign(k: SymbolKind) -> (&'static str, TokenKind) {
    match k {
        SymbolKind::Function => ("ƒ", TokenKind::Function),
        SymbolKind::Type => ("T", TokenKind::Type),
        SymbolKind::Module => ("M", TokenKind::Keyword),
        SymbolKind::Section => ("#", TokenKind::Heading),
    }
}

impl App {
    pub(super) fn outline_panel(&mut self, ui: &mut Ui) {
        let t = theme::current(ui);
        let p = &t.palette;
        ui.add_space(4.0);
        let hint = self.t(T::OutlineFilter);
        let w = ui.available_width() - 10.0;
        ui.add(
            TextEdit::singleline(&mut self.outline.filter)
                .desired_width(w)
                .hint_text(hint),
        );
        ui.add_space(2.0);
        let Some((tab, d)) = self.ws.active() else { return };
        let line = d.buffer.snapshot().line_of(tab.view.primary().head);
        let (id, status) = (d.id, self.outline_of(d));
        let symbols = match status {
            Status::Ready(s) if !s.is_empty() => s,
            Status::Ready(_) => return drop(ui.weak(self.t(T::OutlineEmpty))),
            Status::TooLarge => return drop(ui.weak(self.t(T::OutlineTooLarge))),
            Status::Working => return drop(ui.weak(self.t(T::OutlineWorking))),
        };
        let q = self.outline.filter.trim();
        let shown: Vec<usize> = (0..symbols.len())
            .filter(|&i| q.is_empty() || fuzzy::score(q, &symbols[i].name).is_some())
            .collect();
        if shown.is_empty() {
            ui.weak(self.t(T::NoMatches));
            return;
        }
        let current = at_line(&symbols, line);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical()
            .id_salt(("outline", id.0))
            .auto_shrink(false);
        // İmleç başka bildirime geçince satırı görünür olur; kullanıcının kaydırması bozulmaz.
        if let Some(c) = current.filter(|c| self.outline.seen != Some((id, *c)))
            && let Some(at) = shown.iter().position(|i| *i == c)
        {
            let top = at as f32 * ROW;
            area = area.vertical_scroll_offset((top - ui.available_height() / 2.0).max(0.0));
        }
        self.outline.seen = current.map(|c| (id, c));
        let mut go = None;
        area.show_rows(ui, ROW, shown.len(), |ui, range| {
            for &i in &shown[range] {
                let s = &symbols[i];
                let (rect, r) = row(ui, ROW, current == Some(i), &s.name);
                let depth = if q.is_empty() { s.depth.min(12) } else { 0 };
                let x = rect.left() + 12.0 + depth as f32 * 14.0;
                let y = rect.center().y;
                let (text, kind) = sign(s.kind);
                let font = FontId::monospace(12.5);
                ui.painter().text(
                    pos2(x, y),
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    t.editor.token(kind),
                );
                let x = x + 12.0;
                text_in(ui, pos2(x, y), rect.right() - x - 4.0, &s.name, 13.0, p.text);
                if r.clicked() {
                    go = Some((s.range.clone(), s.line));
                }
            }
        });
        if let Some((range, line)) = go {
            self.outline.seen = at_line(&symbols, line).map(|c| (id, c));
            self.go_to_symbol(range, line);
        }
    }
}
