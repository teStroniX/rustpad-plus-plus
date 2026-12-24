//! Ayarlardaki kod parçacıkları sayfası. Değişiklikler anında kaydedilir.
use super::settings_page::{card, check};
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::i18n::T;
use crate::snippets::{Snippet, clean_name, ready_made};
use crate::theme::Palette;
use egui::{ComboBox, RichText, TextEdit, TextStyle, Ui};

impl App {
    pub(super) fn snippets_page(&mut self, ui: &mut Ui, p: &Palette) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        ui.label(t(T::SnippetHelp));
        ui.weak(t(T::SnippetMarks));
        card(ui, p, None, |ui| {
            let hint = Some(T::SnippetReadyHint);
            check(ui, lang, T::SnippetReady, hint, &mut self.settings.ready_snippets);
        });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t(T::SnippetOwn)).size(13.0).color(p.weak));
            if ui.button(t(T::SnippetAdd)).clicked() {
                self.new_snippet("");
            }
        });
        let own = &mut self.snippets.own.snippet;
        if own.is_empty() {
            ui.weak(t(T::SnippetNone));
        }
        let mut removed = None;
        for (i, s) in own.iter_mut().enumerate() {
            card(ui, p, None, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let edit = TextEdit::singleline(&mut s.name)
                        .font(TextStyle::Monospace)
                        .hint_text(t(T::SnippetName));
                    if ui.add_sized([150.0, 26.0], edit).changed() {
                        s.name = clean_name(&s.name);
                    }
                    let all = t(T::SnippetAnyLanguage);
                    let shown = if s.language.is_empty() { all } else { &s.language };
                    ComboBox::from_id_salt(("snippet_language", i))
                        .width(200.0)
                        .height(320.0)
                        .selected_text(shown.to_owned())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.language, String::new(), all);
                            for l in rp_syntax::languages() {
                                ui.selectable_value(&mut s.language, l.name.to_owned(), l.name);
                            }
                        });
                    if icon_button(ui, Icon::Close, t(T::SnippetRemove)).clicked() {
                        removed = Some(i);
                    }
                });
                ui.add_space(4.0);
                let edit = TextEdit::multiline(&mut s.text)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("SELECT ${1:*}\nFROM ${2:table};$0");
                ui.add(edit);
                ui.add_space(6.0);
            });
        }
        if let Some(i) = removed {
            own.remove(i);
        }
        if !self.settings.ready_snippets {
            return;
        }
        let mut copy = None;
        let mut last: &[&str] = &[];
        for (langs, name, text) in ready_made() {
            if langs != last {
                ui.add_space(12.0);
                ui.label(RichText::new(langs.join(", ")).size(13.0).color(p.weak));
                last = langs;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let label = RichText::new(name).monospace().strong();
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(egui::vec2(64.0, 24.0), left, |ui| {
                    ui.set_min_width(64.0);
                    ui.label(label);
                });
                let tip = format!("{}: {name}", t(T::SnippetCustomize));
                if icon_button(ui, Icon::Copy, &tip).clicked() {
                    copy = Some(Snippet {
                        name: name.into(),
                        language: langs[0].into(),
                        text: text.into(),
                    });
                }
                let line = text.replace(['\n', '\t'], " ");
                ui.add(egui::Label::new(RichText::new(line).monospace().color(p.weak)).truncate());
            });
        }
        if let Some(s) = copy {
            self.snippets.own.snippet.insert(0, s);
            self.toasts.info(t(T::SnippetCopied));
        }
    }
}
