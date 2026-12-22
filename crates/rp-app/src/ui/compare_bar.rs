//! Karşılaştırma çubuğu.
use super::widgets::{Icon, icon_button, toggle};
use crate::app::App;
use crate::compare::Status;
use crate::i18n::{T, fill, number};
use crate::theme;
use egui::{Align, Frame, Layout, Margin, Ui};

impl App {
    pub(super) fn compare_bar(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let lang = self.lang;
        let (text, color, any) = match self.compare_status() {
            Status::Working => (lang.t(T::Comparing).to_owned(), p.weak, false),
            Status::Same => (lang.t(T::CompareSame).to_owned(), p.text, false),
            Status::OnlyEol => (lang.t(T::CompareOnlyEol).to_owned(), p.text, false),
            Status::Differs(Some(i), n) => (
                fill(lang.t(T::DiffPosition), &[&number(i + 1), &number(n)]),
                p.text,
                true,
            ),
            Status::Differs(None, n) => (fill(lang.t(T::DiffCount), &[&number(n)]), p.text, true),
        };
        Frame::new()
            .fill(p.panel)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(any, |ui| {
                        if icon_button(ui, Icon::Up, lang.t(T::PrevDiff)).clicked() {
                            self.go_to_diff(false);
                        }
                        if icon_button(ui, Icon::Down, lang.t(T::NextDiff)).clicked() {
                            self.go_to_diff(true);
                        }
                    });
                    ui.colored_label(color, text);
                    ui.add_space(8.0);
                    let on = &mut self.compare_ignore_space;
                    if toggle(ui, on, lang.t(T::IgnoreSpace), lang.t(T::IgnoreSpaceHint)).changed() {
                        self.focus_editor = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, lang.t(T::EndCompare)).clicked() {
                            self.end_compare();
                        }
                    });
                });
            });
    }
}
