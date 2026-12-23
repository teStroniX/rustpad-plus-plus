//! Bul/değiştir çubuğu.
use super::widgets::{Icon, icon_button, toggle};
use crate::app::App;
use crate::i18n::{T, fill, number};
use crate::theme;
use egui::{Id, Key, Modifiers, TextEdit, Ui};

const FIELD: f32 = 300.0;

impl App {
    pub(super) fn find_bar(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let input = Id::unique("find_input");
        let with = Id::unique("replace_input");
        let focused = ui.memory(|m| m.focused());
        let in_bar = focused == Some(input) || focused == Some(with);
        // Enter'ı metin kutusundan önce al: odak kaybolmasın.
        let enter = |ui: &Ui, m| ui.input_mut(|i| i.consume_key(m, Key::Enter));
        let mut go_prev = focused == Some(input) && enter(ui, Modifiers::SHIFT);
        let mut go_next = focused == Some(input) && enter(ui, Modifiers::NONE);
        let replace_now = focused == Some(with) && enter(ui, Modifiers::NONE);
        let (mut close, mut changed) = (false, false);
        let lang = self.lang;
        let t = |k| lang.t(k);

        ui.horizontal(|ui| {
            let bad = self.find.error.is_some() || self.find.not_found;
            let mut edit = TextEdit::singleline(&mut self.find.query.pattern)
                .id(input)
                .desired_width(FIELD)
                .hint_text(t(T::Find));
            if bad {
                edit = edit.text_color(p.error);
            }
            let r = ui.add(edit);
            if std::mem::take(&mut self.find.focus) {
                r.request_focus();
                select_all(ui, input, &self.find.query.pattern);
            }
            changed |= r.changed();
            let q = &mut self.find.query;
            changed |= toggle(ui, &mut q.case_sensitive, "Aa", t(T::MatchCase)).changed();
            changed |= toggle(ui, &mut q.whole_word, "ab|", t(T::WholeWord)).changed();
            changed |= toggle(ui, &mut q.regex, ".*", t(T::Regex)).changed();
            go_prev |= icon_button(ui, Icon::Up, t(T::FindPrev)).clicked();
            go_next |= icon_button(ui, Icon::Down, t(T::FindNext)).clicked();
            let active = self.ws.active_doc().map(|d| d.key());
            let mut inside = active.is_some_and(|k| self.find.bounds_for(k).is_some());
            if toggle(ui, &mut inside, t(T::InSelectionShort), t(T::InSelection)).changed() {
                self.toggle_find_in_selection();
            }
            toggle(ui, &mut self.find.wrap, t(T::WrapShort), t(T::WrapAround));
            toggle(ui, &mut self.find.mark_all, t(T::MarkShort), t(T::MarkAll));
            let (text, color) = self.find_status(p);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close |= icon_button(ui, Icon::Close, t(T::Close)).clicked();
                ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate());
            });
        });
        if self.find.show_replace {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.find.replacement)
                        .id(with)
                        .desired_width(FIELD)
                        .hint_text(t(T::ReplaceWith)),
                );
                let on = !self.find.query.pattern.is_empty() && self.find.error.is_none();
                let one = ui.add_enabled(on, egui::Button::new(t(T::ReplaceOne)));
                if one.clicked() || (replace_now && on) {
                    self.replace_one();
                }
                let all = ui.add_enabled(on, egui::Button::new(t(T::ReplaceAll)));
                if all.clicked() {
                    self.replace_all();
                }
            });
        }

        if changed {
            self.jump_incremental();
        } else if go_next || go_prev {
            self.jump(go_next);
        }
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        // Esc odağı kare başında kaldırır; önceki karedeki odağa da bakılır.
        let was_in_bar = ui.data_mut(|d| {
            let was = d.get_temp::<bool>(input).unwrap_or(false);
            d.insert_temp(input, in_bar);
            was
        });
        if close || (esc && (in_bar || was_in_bar) && !self.has_modal()) {
            self.close_find();
        }
    }

    fn find_status(&self, p: &theme::Palette) -> (String, egui::Color32) {
        let f = &self.find;
        if let Some(e) = &f.error {
            return (e.message(self.lang.is_turkish()), p.error);
        }
        let Some(r) = &f.results else {
            return (String::new(), p.weak);
        };
        if r.done && r.total == 0 {
            return (self.t(T::NoMatches).to_owned(), p.error);
        }
        let total = number(r.total);
        let current = self.ws.active_tab().and_then(|t| {
            t.view.active_match?;
            f.ordinal(self.ws.focused, &t.view.primary().range())
        });
        let mut s = match current {
            Some(i) => format!("{} / {total}", number(i + 1)),
            None => fill(self.t(T::MatchCount), &[&total]),
        };
        if f.is_scanning() {
            s.push('…');
        }
        if f.wrapped {
            s = format!("{} · {s}", self.t(T::Wrapped));
        }
        (s, p.weak)
    }
}

/// Kutudaki metnin tamamını seçer.
pub(super) fn select_all(ui: &Ui, id: Id, text: &str) {
    select_chars(ui, id, text.chars().count());
}

/// Alanın ilk `n` karakterini seçer.
pub(super) fn select_chars(ui: &Ui, id: Id, n: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let end = CCursor::new(n);
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
    TextEdit::store_state(ui.ctx(), id, state);
}
