//! Satır süzme çubuğu; süzgeci olan sekmenin üstünde durur.
use super::find_bar::select_all;
use super::widgets::{Icon, icon_button, toggle};
use crate::app::App;
use crate::i18n::{T, fill, number};
use crate::theme;
use egui::{Align, Frame, Id, Key, Label, Layout, Margin, RichText, TextEdit, Ui};

impl App {
    pub(super) fn filter_bar(&mut self, ui: &mut Ui, pane: usize) {
        let p = theme::of(ui);
        let lang = self.lang;
        let t = |k| lang.t(k);
        let active = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
        let Some(doc) = active.map(|t| t.doc) else { return };
        let total = self.filter_total(doc);
        let tab = self.ws.panes.get_mut(pane).and_then(|p| p.tabs.get_mut(p.active));
        let Some(f) = tab.and_then(|t| t.filter.as_mut()) else {
            return;
        };
        let input = Id::unique(("filter_input", pane));
        let mut close = false;
        let r = Frame::new()
            .fill(p.panel)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let bad = f.error.is_some() || f.is_empty();
                    let mut edit = TextEdit::singleline(&mut f.query.pattern)
                        .id(input)
                        .desired_width(280.0_f32.min(ui.available_width() * 0.5))
                        .hint_text(t(T::FilterHint));
                    if bad {
                        edit = edit.text_color(p.error);
                    }
                    let r = ui.add(edit);
                    if std::mem::take(&mut f.focus) {
                        r.request_focus();
                        select_all(ui, input, &f.query.pattern);
                    }
                    // Enter metin kutusunun odağını kaldırır; klavye süzülen satırlara geçer.
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let esc = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
                    toggle(ui, &mut f.query.case_sensitive, "Aa", t(T::MatchCase));
                    toggle(ui, &mut f.query.whole_word, "ab|", t(T::WholeWord));
                    toggle(ui, &mut f.query.regex, ".*", t(T::Regex));
                    let (text, color) = match (&f.error, f.count()) {
                        (Some(e), _) => (e.message(lang.is_turkish()), p.error),
                        (None, Some(n)) => (fill(t(T::FilterCount), &[&number(n), &number(total)]), p.weak),
                        _ => (String::new(), p.weak),
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = icon_button(ui, Icon::Close, t(T::Close)).clicked();
                        ui.add(Label::new(RichText::new(text).color(color)).truncate());
                    });
                    close |= esc;
                    (enter, r.has_focus())
                })
                .inner
            })
            .inner;
        if r.1 {
            self.ws.focused = pane;
        }
        if close {
            self.close_filter(pane);
        } else if r.0 {
            self.focus_editor = true;
        }
    }
}
