//! İmlecin satırının sonunda, satırı en son kimin ne zaman değiştirdiği.
use super::widgets::text_in;
use crate::app::App;
use crate::documents::DocId;
use crate::history::short;
use crate::i18n::T;
use crate::theme;
use egui::{Id, Rect, Sense, Ui, pos2, vec2};

/// Bundan dar yere yazılmaz.
const MIN: f32 = 90.0;

impl App {
    pub(super) fn blame_note(&mut self, ui: &Ui, pane: usize, id: DocId, rect: Rect) {
        if !self.settings.git_blame || self.ws.focused != pane || self.is_comparing() {
            return;
        }
        let tab = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
        let (Some(tab), Some(d)) = (tab, self.ws.docs.get(&id)) else {
            return;
        };
        if tab.filter.is_some() || self.completion.is_shown() {
            return;
        }
        let s = d.buffer.snapshot();
        let line = s.line_of(tab.view.primary().head);
        let Some((who, _)) = self.line_author(id, line) else {
            return;
        };
        let end = s.line_range(line).map_or(0, |r| r.end);
        let Some(at) = tab.view.rect_of(end) else { return };
        let x = at.left() + 28.0;
        // Kaydırma çubuğu ve küçük harita açık kalır.
        let map = if self.settings.minimap { 90.0 } else { 0.0 };
        let width = rect.right() - 16.0 - map - x;
        if width < MIN || x < rect.left() {
            return;
        }
        let ago = self.ago(who.time);
        let text = format!("{}, {ago} · {}", who.author, who.title);
        let color = theme::of(ui).weak.gamma_multiply(0.8);
        let w = text_in(ui, pos2(x, at.center().y), width, &text, 12.5, color);
        // Yalnızca üstüne gelmeyi izler; tıklama editöre kalır.
        let area = Rect::from_min_size(pos2(x, at.top()), vec2(w, at.height()));
        let r = ui.interact(area, Id::unique("blame_note"), Sense::hover());
        r.on_hover_ui(|ui| {
            ui.strong(&who.title);
            ui.label(format!("{}, {ago}  ({})", who.author, short(&who.hash)));
            ui.weak(self.t(T::BlameHint));
        });
    }
}
