//! Ayarlar penceresi. Değişiklikler anında uygulanır ve kaydedilir.
use crate::app::App;
use crate::i18n::T;
use crate::settings::{LanguagePref, Settings, ThemePref};
use egui::{Align2, ComboBox, Context, Grid, Id, Key, Slider, Ui, Window};

impl App {
    pub(super) fn settings_window(&mut self, ctx: &Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let lang = self.lang;
        let t = |k| lang.t(k);
        Window::new(t(T::Settings).trim_end_matches('…'))
            .id(Id::unique("settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                let s = &mut self.settings;
                let grid = Grid::new("settings_grid").num_columns(2).spacing([24.0, 10.0]);
                grid.show(ui, |ui| {
                    let system = t(T::FollowSystem);
                    ui.label(t(T::UiLanguage));
                    let languages = [
                        (LanguagePref::System, system),
                        (LanguagePref::Turkish, "Türkçe"),
                        (LanguagePref::English, "English"),
                    ];
                    choice(ui, "lang", &mut s.language, &languages);
                    ui.end_row();
                    ui.label(t(T::ThemeLabel));
                    let themes = [
                        (ThemePref::System, system),
                        (ThemePref::Light, t(T::ThemeLight)),
                        (ThemePref::Dark, t(T::ThemeDark)),
                    ];
                    choice(ui, "theme", &mut s.theme, &themes);
                    ui.end_row();
                    ui.label(t(T::FontSize));
                    ui.add(Slider::new(&mut s.font_size, Settings::FONT_RANGE).step_by(1.0));
                    ui.end_row();
                    ui.label(t(T::TabWidth));
                    ui.add(Slider::new(&mut s.tab_width, Settings::TAB_RANGE));
                    ui.end_row();
                });
                ui.separator();
                for (value, label) in [
                    (&mut s.insert_spaces, T::InsertSpaces),
                    (&mut s.word_wrap, T::WordWrap),
                    (&mut s.show_whitespace, T::Whitespace),
                    (&mut s.line_numbers, T::LineNumbers),
                    (&mut s.minimap, T::Minimap),
                    (&mut s.toolbar, T::Toolbar),
                    (&mut s.search_respects_gitignore, T::RespectGitignore),
                    (&mut s.restore_session, T::RestoreSession),
                ] {
                    ui.checkbox(value, t(label));
                }
            });
        let esc = !self.has_modal() && ctx.input(|i| i.key_pressed(Key::Escape));
        if !open || esc {
            self.settings_open = false;
            self.focus_editor = true;
        }
    }
}

fn choice<V: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut V, options: &[(V, &str)]) {
    let current = options.iter().find(|o| o.0 == *value).map_or("", |o| o.1);
    ComboBox::from_id_salt(id)
        .width(190.0)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (v, label) in options {
                ui.selectable_value(value, *v, *label);
            }
        });
}
