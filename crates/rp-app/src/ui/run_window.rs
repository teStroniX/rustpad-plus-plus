//! Uzantıya göre çalıştırma komutlarının penceresi. Değişiklikler anında kaydedilir.
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::i18n::{T, fill};
use crate::run::{self, Automatic};
use egui::{
    Align, Align2, Context, Id, Key, Layout, Role, ScrollArea, TextEdit, TextStyle, WidgetInfo, Window, vec2,
};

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

    pub(super) fn run_window(&mut self, ctx: &Context) {
        let Some(mut rows) = self.run_rows.take() else {
            return;
        };
        let lang = self.lang;
        let t = |k| lang.t(k);
        let (mut open, mut changed) = (true, false);
        let screen = ctx.content_rect();
        Window::new(t(T::RunCommands).trim_end_matches('…'))
            .id(Id::unique("run_commands"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .show(ctx, |ui| {
                let width = (screen.width() - 60.0).clamp(260.0, 600.0);
                ui.set_width(width);
                ui.label(t(T::RunHelp));
                ui.weak(t(T::RunMarks));
                ui.separator();
                let height = (screen.height() - 230.0).clamp(80.0, 380.0);
                let area = ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, true]);
                let mut removed = None;
                area.show(ui, |ui| {
                    let label = |ui: &mut egui::Ui, text: egui::RichText| {
                        let size = vec2(EXTENSION, ROW);
                        let left = Layout::left_to_right(Align::Center);
                        ui.allocate_ui_with_layout(size, left, |ui| {
                            ui.set_min_width(EXTENSION);
                            ui.label(text);
                        });
                    };
                    ui.horizontal(|ui| {
                        label(ui, egui::RichText::new(t(T::RunExtension)).weak());
                        ui.weak(t(T::RunCommand));
                    });
                    for (i, r) in rows.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let name = format!("{} .{}", t(T::RunCommand), r.extension);
                            if r.known {
                                label(ui, egui::RichText::new(format!(".{}", r.extension)).monospace());
                            } else {
                                let edit = TextEdit::singleline(&mut r.extension)
                                    .font(TextStyle::Monospace)
                                    .hint_text("sql");
                                let e = ui.add_sized([EXTENSION, ROW], edit);
                                e.widget_info(|| {
                                    WidgetInfo::labeled(Role::TextInput, true, t(T::RunExtension))
                                });
                                changed |= e.changed();
                                if r.extension.is_empty() && std::mem::take(&mut r.focus) {
                                    e.request_focus();
                                    e.scroll_to_me(None);
                                }
                            }
                            let edit = TextEdit::singleline(&mut r.command)
                                .font(TextStyle::Monospace)
                                .hint_text(r.hint.as_str());
                            // Sağda silme düğmesinin ve kaydırma çubuğunun yeri kalır.
                            let e = ui.add_sized([width - EXTENSION - 60.0, ROW], edit);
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
                });
                if let Some(i) = removed {
                    rows.remove(i);
                    changed = true;
                }
                ui.add_space(4.0);
                if ui.button(t(T::RunAdd)).clicked() {
                    rows.push(Row {
                        extension: String::new(),
                        command: String::new(),
                        hint: t(T::RunNoDefault).to_owned(),
                        known: false,
                        focus: true,
                    });
                }
            });
        if changed {
            let rule = |r: &Row| (run::clean_extension(&r.extension), r.command.trim().to_owned());
            let rules = rows.iter().map(rule);
            self.settings.run = rules.filter(|(e, c)| !e.is_empty() && !c.is_empty()).collect();
        }
        let esc = !self.has_modal() && ctx.input(|i| i.key_pressed(Key::Escape));
        if open && !esc {
            self.run_rows = Some(rows);
        } else {
            self.focus_editor = true;
        }
    }
}
