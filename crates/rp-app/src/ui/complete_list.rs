//! İmlecin altında açılan öneri listesi.
use super::widgets::{row, text_in};
use crate::app::App;
use crate::complete::Kind;
use crate::i18n::T;
use crate::theme;
use egui::{Area, FontId, Frame, Id, Margin, Order, Rect, ScrollArea, Ui, pos2, vec2};

const ROW: f32 = 22.0;
/// Bir seferde görünen satır.
const SHOWN: usize = 9;

impl App {
    pub(super) fn completion_list(&mut self, ui: &Ui, pane: usize) {
        let Some(p) = self
            .completion
            .popup
            .as_ref()
            .filter(|p| p.pane == pane && !p.items.is_empty())
        else {
            return;
        };
        let tab = self.ws.panes.get(pane).and_then(|x| x.tabs.get(x.active));
        // İmleç ekranın dışına kaydırıldıysa liste görünmez ama açık kalır.
        let Some(at) = tab.and_then(|t| t.view.rect_of(p.start)) else {
            return;
        };
        let c = theme::of(ui);
        let font = FontId::monospace(13.0);
        let longest = p.items.iter().map(|i| i.text.chars().count()).max().unwrap_or(0);
        let glyph = ui.ctx().fonts_mut(|f| f.glyph_width(&font, 'a'));
        let width = (longest as f32 * glyph + 40.0).clamp(180.0, 460.0);
        let height = ROW * p.items.len().min(SHOWN) as f32;
        let screen = ui.ctx().content_rect();
        let (total_h, total_w) = (height + 10.0, width + 10.0);
        let y = if at.bottom() + total_h + 4.0 <= screen.bottom() {
            at.bottom() + 2.0
        } else {
            at.top() - total_h - 2.0
        };
        let x = (at.left() - 9.0).min(screen.right() - total_w).max(screen.left());
        let (selected, typed) = (p.selected, p.prefix.clone());
        let mut clicked = None;
        let moved = Id::unique("completion_selected");
        let scroll = ui.data_mut(|d| {
            let last = d.get_temp::<usize>(moved);
            d.insert_temp(moved, selected);
            last != Some(selected)
        });
        Area::new(Id::unique("completion"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, y))
            .constrain(false)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ScrollArea::vertical().max_height(height).show(ui, |ui| {
                            for (i, item) in p.items.iter().enumerate() {
                                let (rect, r) = row(ui, ROW, i == selected, &item.text);
                                if i == selected && scroll {
                                    ui.scroll_to_rect(rect, None);
                                }
                                paint_word(ui, rect, &item.text, &typed, &font);
                                let sign = match item.kind {
                                    Kind::Word => None,
                                    Kind::Keyword => Some(("ƒ", T::Keyword)),
                                    Kind::Snippet => Some(("{}", T::Snippet)),
                                };
                                if let Some((sign, tip)) = sign {
                                    let w = 12.0;
                                    let at = pos2(rect.right() - w - 4.0, rect.center().y);
                                    text_in(ui, at, w + 4.0, sign, 12.0, c.weak);
                                    r.clone().on_hover_text(self.lang.t(tip));
                                }
                                if r.clicked() {
                                    clicked = Some(i);
                                }
                            }
                        });
                    });
            });
        if let (Some(i), Some(p)) = (clicked, &mut self.completion.popup) {
            p.selected = i;
            self.ws.focused = pane;
            self.accept_completion();
        }
    }
}

/// Sözcüğün yazılan bölümü vurgu rengindedir.
fn paint_word(ui: &Ui, rect: Rect, word: &str, typed: &str, font: &FontId) {
    let c = theme::of(ui);
    let n = typed.chars().count();
    let split = word.char_indices().nth(n).map_or(word.len(), |(i, _)| i);
    let mut job = egui::text::LayoutJob::default();
    for (text, color) in [(&word[..split], c.accent), (&word[split..], c.text)] {
        job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 30.0);
    let galley = ui.painter().layout_job(job);
    let at = rect.left_center() + vec2(6.0, -galley.size().y / 2.0);
    ui.painter().galley(at, galley, c.text);
}
