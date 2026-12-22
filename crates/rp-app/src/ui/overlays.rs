//! Palet, sorular, satıra git, hakkında ve bildirimler.
use super::widgets::{primary_button, row, text_in};
use crate::app::App;
use crate::documents::DocId;
use crate::i18n::{T, fill};
use crate::pick::{Pick, PickKind};
use crate::prompts::{Answer, Prompt};
use crate::theme::Palette;
use crate::toasts::Kind;
use egui::{
    Align, Align2, Area, Color32, Context, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Order, RichText,
    ScrollArea, Stroke, TextEdit, Ui, pos2, vec2,
};

/// Seçim penceresinin üstündeki boşluk.
const TOP: f32 = 48.0;
const ROW: f32 = 28.0;
const VISIBLE: f32 = ROW * 12.0;

pub(crate) fn pick_id() -> Id {
    Id::unique("pick")
}
fn goto_id() -> Id {
    Id::unique("goto")
}

impl App {
    /// Açık pencerede yazının gideceği alan.
    pub fn input_target(&self) -> Option<Id> {
        let id = if self.pick.is_some() {
            pick_id()
        } else if self.goto_input.is_some() {
            goto_id()
        } else {
            return None;
        };
        self.prompts.is_empty().then(|| id.with("input"))
    }

    pub(super) fn overlays(&mut self, ctx: &Context, p: &Palette) {
        self.pick_window(ctx, p);
        self.goto_window(ctx);
        self.about_window(ctx);
        self.prompt_window(ctx);
        self.toast_area(ctx, p);
    }

    fn pick_window(&mut self, ctx: &Context, p: &Palette) {
        let Some(mut pick) = self.pick.take() else {
            return;
        };
        let (mut run, mut close) = (false, false);
        ctx.input_mut(|i| {
            for (key, d) in [
                (Key::ArrowDown, 1),
                (Key::ArrowUp, -1),
                (Key::PageDown, 10),
                (Key::PageUp, -10),
            ] {
                for _ in 0..i.count_and_consume_key(Modifiers::NONE, key) {
                    pick.step(d);
                }
            }
            run = i.consume_key(Modifiers::NONE, Key::Enter);
            close = i.key_pressed(Key::Escape);
        });
        let id = pick_id();
        let hint = self.t(match pick.kind {
            PickKind::Commands => T::PickCommandHint,
            PickKind::Language => T::PickLanguage,
            PickKind::Reopen => T::ReopenEncoding,
            PickKind::Convert => T::ConvertEncoding,
            PickKind::Eol => T::PickEol,
            PickKind::Recent => T::RecentFiles,
            PickKind::Compare => T::CompareWith,
            PickKind::Theme => T::PickTheme,
            PickKind::Terminal => T::PickTerminal,
        });
        // Denenen tema gölgesiz görünsün.
        let shade = if pick.kind == PickKind::Theme { 0 } else { 40 };
        let modal = Modal::new(id)
            .area(Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, TOP)))
            .frame(Frame::popup(&ctx.global_style()).inner_margin(Margin::same(8)))
            .backdrop_color(Color32::from_black_alpha(shade));
        let resp = modal.show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 40.0).clamp(240.0, 580.0));
            let input = ui.add(
                TextEdit::singleline(&mut pick.query)
                    .id(id.with("input"))
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 6))
                    .hint_text(hint),
            );
            input.request_focus();
            if input.changed() {
                pick.filter();
            }
            ui.add_space(4.0);
            if pick.shown.is_empty() {
                ui.weak(self.t(T::NoMatches));
            } else {
                run |= pick_rows(ui, id, &mut pick, p);
            }
        });
        if run && let Some(a) = pick.action() {
            self.run_pick(a);
        } else if close || resp.backdrop_response.clicked() {
            self.focus_editor = true;
        } else {
            self.pick = Some(pick);
        }
    }

    fn goto_window(&mut self, ctx: &Context) {
        let Some(mut text) = self.goto_input.take() else {
            return;
        };
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let id = goto_id();
        let lines = self
            .ws
            .active_doc()
            .map_or(1, |d| d.buffer.snapshot().line_count());
        let (ok, cancel) = dialog(ctx, id, |ui| {
            ui.set_width(280.0);
            ui.label(RichText::new(self.t(T::GoToLine)).strong());
            let input = TextEdit::singleline(&mut text)
                .id(id.with("input"))
                .desired_width(f32::INFINITY)
                .hint_text(format!("1 - {lines}"));
            ui.add(input).request_focus();
            buttons(ui, |ui| {
                let ok = primary_button(ui, self.t(T::Go)).clicked();
                let cancel = ui.button(self.t(T::Cancel)).clicked();
                (ok, cancel)
            })
        });
        if esc || cancel {
            self.focus_editor = true;
        } else if !((ok || enter) && self.go_to_line(&text)) {
            self.goto_input = Some(text);
        }
    }

    fn about_window(&mut self, ctx: &Context) {
        if !self.about_open {
            return;
        }
        let close = dialog(ctx, Id::unique("about"), |ui| {
            ui.set_width(300.0);
            ui.heading("Rustpad++");
            ui.weak(fill(self.t(T::Version), &[env!("CARGO_PKG_VERSION")]));
            ui.label(self.t(T::AboutText));
            buttons(ui, |ui| ui.button(self.t(T::Close)).clicked())
        });
        if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.about_open = false;
            self.focus_editor = true;
        }
    }

    fn prompt_window(&mut self, ctx: &Context) {
        let Some(prompt) = self.prompts.front().cloned() else {
            return;
        };
        let name = |id: &DocId| {
            let doc = self.ws.docs.get(id);
            doc.map(|d| self.doc_name(d)).unwrap_or_default()
        };
        let t = |k| self.t(k);
        let (title, body, primary, secondary) = match &prompt {
            Prompt::Close { doc } => (
                fill(t(T::AskSave), &[&name(doc)]),
                t(T::AskSaveBody).to_owned(),
                T::Save,
                Some(T::DontSave),
            ),
            Prompt::Quit { docs } => {
                let list: Vec<_> = docs.iter().take(12).map(|d| format!("•  {}", name(d))).collect();
                (
                    t(T::AskQuit).to_owned(),
                    list.join("\n"),
                    T::SaveAll,
                    Some(T::DontSave),
                )
            }
            Prompt::Conflict { path, .. } => (
                t(T::AskOverwrite).to_owned(),
                fill(t(T::AskOverwriteBody), &[&path.to_string_lossy()]),
                T::Overwrite,
                Some(T::SaveAs),
            ),
            Prompt::Unencodable { encoding, .. } => (
                t(T::AskUtf8).to_owned(),
                fill(t(T::AskUtf8Body), &[encoding]),
                T::SaveUtf8,
                None,
            ),
            Prompt::Lossy { path, .. } => (
                t(T::AskLossy).to_owned(),
                fill(t(T::AskLossyBody), &[&path.to_string_lossy()]),
                T::Overwrite,
                Some(T::SaveAs),
            ),
            Prompt::Reload { doc, .. } => (
                fill(t(T::AskReload), &[&name(doc)]),
                t(T::AskReloadBody).to_owned(),
                T::ReloadDiscard,
                None,
            ),
            // Güvenli seçenek (vazgeç) öne çıkar.
            Prompt::BackupFailed { error } => (
                t(T::AskQuitAnyway).to_owned(),
                fill(t(T::BackupFailed), &[error]),
                T::Cancel,
                Some(T::QuitAnyway),
            ),
        };
        let mut answer = dialog(ctx, Id::unique("prompt"), |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(title).size(15.0).strong());
            ui.label(body);
            buttons(ui, |ui| {
                let mut a = None;
                if primary_button(ui, t(primary)).clicked() {
                    let cancel = primary == T::Cancel;
                    a = Some(if cancel { Answer::Cancel } else { Answer::Primary });
                }
                if let Some(s) = secondary
                    && ui.button(t(s)).clicked()
                {
                    a = Some(Answer::Secondary);
                }
                if primary != T::Cancel && ui.button(t(T::Cancel)).clicked() {
                    a = Some(Answer::Cancel);
                }
                a
            })
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            answer = Some(Answer::Cancel);
        }
        if let Some(a) = answer {
            self.prompts.pop_front();
            self.answers.push((prompt, a));
        }
    }

    fn toast_area(&mut self, ctx: &Context, p: &Palette) {
        if self.toasts.0.is_empty() {
            return;
        }
        let mut dismissed = None;
        Area::new(Id::unique("toasts"))
            .order(Order::Tooltip)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-14.0, -38.0))
            .show(ctx, |ui| {
                for (i, t) in self.toasts.0.iter().enumerate() {
                    let error = t.kind == Kind::Error;
                    let color = if error { p.error } else { p.border };
                    let frame = Frame::popup(ui.style())
                        .stroke(Stroke::new(1.0, color))
                        .inner_margin(Margin::symmetric(12, 8));
                    let r = frame.show(ui, |ui| {
                        ui.set_max_width(400.0);
                        ui.add(egui::Label::new(&t.text).wrap());
                    });
                    if r.response.interact(egui::Sense::click()).clicked() {
                        dismissed = Some(i);
                    }
                }
            });
        if let Some(i) = dismissed {
            self.toasts.0.remove(i);
        }
    }
}

/// Palet satırları; tıklanırsa `true`.
fn pick_rows(ui: &mut Ui, id: Id, pick: &mut Pick, p: &Palette) -> bool {
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut clicked = false;
    // egui pencerenin son boyunu hatırlar ve yeni içeriği ona sığdırır; kısa bir listeden sonra
    // küçük kalmaması için yükseklik ekrandan hesaplanır (70: arama kutusu ve kenarlar).
    let room = ui.ctx().content_rect().height() - TOP - 70.0;
    let visible = room.clamp(ROW * 2.0, VISIBLE);
    let mut area = ScrollArea::vertical()
        .max_height(visible)
        .min_scrolled_height(visible)
        .id_salt("pick_rows");
    if std::mem::take(&mut pick.scroll) {
        // Seçili satır görünür kalsın.
        let top = pick.selected as f32 * ROW;
        let old = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        area = area.vertical_scroll_offset(old.clamp((top + ROW - visible).max(0.0), top));
    }
    let out = area.show_rows(ui, ROW, pick.shown.len(), |ui, range| {
        for i in range {
            let item = &pick.items[pick.shown[i]];
            let (rect, r) = row(ui, ROW, i == pick.selected, &item.label);
            let y = rect.center().y;
            let mut detail = item.detail.clone();
            if item.current {
                detail.push_str("  ✓");
            }
            let font = egui::FontId::proportional(12.0);
            let full = ui.painter().layout_no_wrap(detail.clone(), font, p.weak).size().x;
            let w = full.min(rect.width() * 0.55);
            let left = rect.right() - w - 10.0;
            text_in(ui, pos2(left, y), w + 1.0, &detail, 12.0, p.weak);
            let start = rect.left() + 10.0;
            text_in(ui, pos2(start, y), left - start - 10.0, &item.label, 13.5, p.text);
            if r.clicked() {
                pick.selected = i;
                clicked = true;
            }
        }
    });
    let y = out.state.clamped_offset().y;
    ui.data_mut(|d| d.insert_temp(id, y));
    clicked
}

fn dialog<R>(ctx: &Context, id: Id, content: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::popup(&ctx.global_style()).inner_margin(Margin::same(18));
    let show = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        content(ui)
    };
    Modal::new(id).frame(frame).show(ctx, show).inner
}

/// Sağa yaslı düğme satırı; ilk eklenen en sağdadır.
fn buttons<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(4.0);
    let size = vec2(ui.available_width(), 27.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), content)
        .inner
}
