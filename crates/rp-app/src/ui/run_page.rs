//! Ayarlardaki, uzantıya göre çalıştırma komutları sayfası. Değişiklikler anında kaydedilir.
use super::settings_page::{card, check};
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::i18n::{T, fill};
use crate::run::{self, Automatic};
use egui::{Align, Layout, RichText, Role, TextEdit, TextStyle, Ui, WidgetInfo, vec2};

const EXTENSION: f32 = 76.0;
const ROW: f32 = 25.0;

pub struct Row {
    extension: String,
    command: String,
    /// Kural yokken yapılacak iş.
    hint: String,
    /// Bilinen uzantı: değiştirilemez ve silinemez.
    known: bool,
    focus: bool,
}

impl App {
    /// Etkin belgenin uzantısı en üstte durur.
    pub fn open_run_commands(&mut self) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let row = |extension: &str, hint: String, known| Row {
            extension: extension.to_owned(),
            command: self.settings.run.get(extension).cloned().unwrap_or_default(),
            hint,
            known,
            focus: false,
        };
        let mut rows: Vec<Row> = vec![];
        for (ext, how) in run::automatic(&path) {
            let hint = match how {
                Automatic::Command(c) => c,
                Automatic::Browser => self.t(T::RunBrowser).to_owned(),
                Automatic::Missing(names) => fill(self.t(T::RunNotFound), &[&names]),
            };
            rows.push(row(ext, hint, true));
        }
        let example = || self.t(T::RunNoDefault).to_owned();
        for ext in self.settings.run.keys() {
            if !rows.iter().any(|r| r.extension == *ext) {
                rows.push(row(ext, example(), false));
            }
        }
        rows.sort_by(|a, b| a.extension.cmp(&b.extension));
        let doc = self.ws.active_doc();
        let own = doc.and_then(|d| match &d.path {
            Some(p) => p.extension().map(|e| e.to_string_lossy().to_lowercase()),
            None => run::extension(d.hl.language().name).map(str::to_owned),
        });
        if let Some(ext) = own {
            let at = rows.iter().position(|r| r.extension == ext);
            let mut first = at.map_or_else(|| row(&ext, example(), false), |i| rows.remove(i));
            first.focus = true;
            rows.insert(0, first);
        }
        self.run_rows = Some(rows);
    }

    pub(super) fn run_page(&mut self, ui: &mut Ui) {
        let Some(mut rows) = self.run_rows.take() else {
            return;
        };
        let lang = self.lang;
        let t = |k| lang.t(k);
        let mut changed = false;
        let p = crate::theme::of(ui);
        card(ui, p, None, |ui| {
            let hint = Some(T::RunInsideHint);
            check(ui, lang, T::RunInside, hint, &mut self.settings.run_inside);
        });
        ui.add_space(14.0);
        ui.label(t(T::RunHelp));
        ui.weak(t(T::RunMarks));
        ui.add_space(10.0);
        let width = ui.available_width();
        let label = |ui: &mut Ui, text: RichText| {
            let left = Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(vec2(EXTENSION, ROW), left, |ui| {
                ui.set_min_width(EXTENSION);
                ui.label(text);
            });
        };
        ui.horizontal(|ui| {
            label(ui, RichText::new(t(T::RunExtension)).weak());
            ui.weak(t(T::RunCommand));
        });
        let mut removed = None;
        for (i, r) in rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let name = format!("{} .{}", t(T::RunCommand), r.extension);
                if r.known {
                    label(ui, RichText::new(format!(".{}", r.extension)).monospace());
                } else {
                    let edit = TextEdit::singleline(&mut r.extension)
                        .font(TextStyle::Monospace)
                        .hint_text("sql");
                    let e = ui.add_sized([EXTENSION, ROW], edit);
                    e.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t(T::RunExtension)));
                    changed |= e.changed();
                    if r.extension.is_empty() && std::mem::take(&mut r.focus) {
                        e.request_focus();
                        e.scroll_to_me(None);
                    }
                }
                let edit = TextEdit::singleline(&mut r.command)
                    .font(TextStyle::Monospace)
                    .hint_text(r.hint.as_str());
                // Sağda silme düğmesinin yeri kalır.
                let e = ui.add_sized([width - EXTENSION - 44.0, ROW], edit);
                e.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, &name));
                changed |= e.changed();
                if std::mem::take(&mut r.focus) {
                    e.request_focus();
                }
                if !r.known && icon_button(ui, Icon::Close, t(T::RunRemove)).clicked() {
                    removed = Some(i);
                }
            });
        }
        if let Some(i) = removed {
            rows.remove(i);
            changed = true;
        }
        ui.add_space(8.0);
        if ui.button(t(T::RunAdd)).clicked() {
            rows.push(Row {
                extension: String::new(),
                command: String::new(),
                hint: t(T::RunNoDefault).to_owned(),
                known: false,
                focus: true,
            });
        }
        if changed {
            let rule = |r: &Row| (run::clean_extension(&r.extension), r.command.trim().to_owned());
            let rules = rows.iter().map(rule);
            self.settings.run = rules.filter(|(e, c)| !e.is_empty() && !c.is_empty()).collect();
        }
        self.run_rows = Some(rows);
    }
}
