//! Git değişikliği penceresi: satırların son commit'teki hali ve geri alma.
use super::widgets::{Icon, icon_button, primary_button};
use crate::app::App;
use crate::compare::transfer::lines_text;
use crate::git::marked;
use crate::i18n::{T, fill, number};
use crate::theme;
use egui::{Align, Area, Context, FontId, Frame, Id, Key, Label, Layout, Order, RichText, ScrollArea, vec2};

/// Pencerede gösterilen en çok eski satır.
const MAX_LINES: usize = 500;
const MAX_LINE: usize = 1000;

impl App {
    pub(super) fn git_peek(&mut self, ctx: &Context) {
        let Some(peek) = &mut self.peek else { return };
        let fresh = std::mem::take(&mut peek.fresh);
        let (key, at, mut pos) = (peek.key, peek.at, peek.pos);
        // Belge değiştiyse ya da başka sekmeye geçildiyse pencere kapanır.
        let same = self.ws.active_doc().is_some_and(|d| d.key() == key);
        let found = self.git_hunks().filter(|(h, _)| same && at < h.len());
        let Some((hunks, [base, now])) = found.filter(|_| !self.has_modal()) else {
            self.peek = None;
            return;
        };
        let h = &hunks[at];
        let lines = marked(h, &now);
        if let Some(p) = self.ws.active_tab().and_then(|t| t.view.below_lines(lines)) {
            pos = Some(p);
        }
        let lang = self.lang;
        let tr = |k| lang.t(k);
        let (mut step, mut revert, mut close) = (None, false, false);
        let area = Area::new(Id::unique("git_peek"))
            .order(Order::Foreground)
            .constrain(true)
            .fixed_pos(pos.unwrap_or_else(|| ctx.content_rect().center()));
        let width = (ctx.content_rect().width() - 120.0).clamp(260.0, 640.0);
        let out = area.show(ctx, |ui| {
            let t = theme::current(ui);
            Frame::popup(ui.style()).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    let kind = if h.left.is_empty() {
                        T::ChangeAdded
                    } else if h.right.is_empty() {
                        T::ChangeRemoved
                    } else {
                        T::ChangeOld
                    };
                    let place = fill(tr(T::ChangeOf), &[&number(at + 1), &number(hunks.len())]);
                    ui.label(RichText::new(place).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = icon_button(ui, Icon::Close, tr(T::Close)).clicked();
                        if icon_button(ui, Icon::Down, tr(T::NextChange)).clicked() {
                            step = Some(true);
                        }
                        if icon_button(ui, Icon::Up, tr(T::PrevChange)).clicked() {
                            step = Some(false);
                        }
                        if !h.left.is_empty() && icon_button(ui, Icon::Copy, tr(T::CopyOld)).clicked() {
                            let text = lines_text(&base, &h.left, b"\n");
                            ui.ctx().copy_text(String::from_utf8_lossy(&text).into_owned());
                        }
                        revert = primary_button(ui, tr(T::RevertHere)).clicked();
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(RichText::new(tr(kind)).color(t.palette.weak)).truncate());
                        });
                    });
                });
                if h.left.is_empty() {
                    return;
                }
                ui.add_space(4.0);
                let area = ScrollArea::both().id_salt("git_peek_text").max_height(230.0);
                Frame::new()
                    .fill(t.editor.diff.removed)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        area.auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
                            let end = h.left.end.min(h.left.start + MAX_LINES);
                            for l in h.left.start..end {
                                let r = base.line_range(l).unwrap_or(0..0);
                                let text = base.read(r.start..r.end.min(r.start + MAX_LINE));
                                let text = String::from_utf8_lossy(&text).replace('\t', "    ");
                                // Boş satır da yer kaplasın.
                                let text = if text.is_empty() { " ".into() } else { text };
                                let text = RichText::new(text).font(FontId::monospace(13.0));
                                ui.add(Label::new(text.color(t.palette.text)).extend());
                            }
                            if end < h.left.end {
                                let left = number(h.left.end - end);
                                ui.label(fill(tr(T::ChangeMore), &[&left]));
                            }
                        });
                    });
            });
        });
        let outside = ctx.input(|i| {
            let p = i.pointer.interact_pos();
            i.pointer.any_pressed() && p.is_some_and(|p| !out.response.rect.contains(p))
        });
        if let Some(p) = &mut self.peek {
            p.pos = pos;
        }
        if revert {
            self.peek = None;
            self.revert_hunks(&[at]);
        } else if let Some(forward) = step {
            self.step_change(forward);
        } else if close || ctx.input(|i| i.key_pressed(Key::Escape)) || (outside && !fresh) {
            self.peek = None;
            self.focus_editor = close || !outside;
        }
    }
}
