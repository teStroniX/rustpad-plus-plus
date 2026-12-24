//! Durum çubuğu.
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::documents::eol_name;
use crate::i18n::{T, fill, number};
use crate::pick::{PickKind, encoding_name};
use crate::theme;
use crate::ui::widgets::{Icon, paint};
use egui::{Align, Button, Layout, RichText, Ui};
use rp_ops::Op;
use rp_text::{Selection, Snapshot};

/// Bundan uzun seçimde karakter yerine bayt gösterilir.
const COUNT_LIMIT: usize = 1024 * 1024;

impl App {
    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let tab_width = self.settings.tab_width;
        let macros = self.macro_status();
        let u = &self.updates;
        let update = match &u.found {
            _ if u.ready => Some(self.t(T::UpdateRestart).to_owned()),
            Some(r) => Some(fill(
                self.t(T::UpdateNew),
                &[&crate::update::version_text(r.version)],
            )),
            None => None,
        };
        let Some((tab, doc)) = self.ws.active_mut() else {
            return;
        };
        let s = doc.buffer.snapshot();
        let (line, col) = tab.view.caret_position(&doc.buffer, tab_width);
        let overwrite = tab.view.overwrite();
        let carets = tab.view.selections().len();
        let selected = selected_size(&s, tab.view.selections());
        let (format, on_disk) = (doc.format, doc.stamp.is_some());
        let language = doc.hl.language().name;
        let progress = (!s.index_ready()).then(|| s.index_progress());
        let (saving, follow) = (doc.saving.is_some(), doc.follow);
        let lang = self.lang;
        let t = |k| lang.t(k);
        // Dal ve uzakla fark; sayılar Git paneli kullanılınca bilinir.
        let branch = self.scm.head.as_ref().map(|h| {
            let s = self.scm.ready();
            let count = |arrow, n| {
                if n > 0 {
                    format!(" {arrow}{}", number(n))
                } else {
                    String::new()
                }
            };
            let (up, down) = s.map_or((0, 0), |s| (s.ahead, s.behind));
            let mut name: String = h.chars().take(40).collect();
            if name.len() < h.len() {
                name.push('…');
            }
            format!("{name}{}{}", count('↓', down), count('↑', up))
        });

        ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        let link = |ui: &mut Ui, text: &str, tip: &str| {
            ui.add(Button::new(RichText::new(text).color(p.weak)).frame_when_inactive(false))
                .on_hover_text(tip)
        };
        ui.horizontal_centered(|ui| {
            if let Some(b) = branch {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 16.0), egui::Sense::hover());
                paint(ui, Icon::Branch, r.center(), 13.0, p.weak);
                if link(ui, &b, t(T::GitPanel)).clicked() {
                    self.queue.push(Cmd::GitPanel);
                }
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.add_space(12.0);
            }
            let pos = fill(t(T::Position), &[&number(line + 1), &number(col + 1)]);
            if link(ui, &pos, t(T::GoToLine)).clicked() {
                self.queue.push(Cmd::GoToLine);
            }
            let info = |ui: &mut Ui, k, n| ui.colored_label(p.weak, fill(t(k), &[&number(n)]));
            if carets > 1 {
                info(ui, T::Carets, carets);
            }
            if selected > 0 {
                info(ui, T::Selected, selected);
            }
            info(ui, T::Length, s.len());
            info(ui, T::Lines, s.line_count());
            if let Some(text) = macros {
                ui.colored_label(p.error, text);
            }
            if follow {
                ui.colored_label(p.accent, t(T::Following));
            }
            if let Some(f) = progress {
                let percent = ((f * 100.0) as u32).to_string();
                ui.colored_label(p.accent, fill(t(T::Indexing), &[&percent]));
            } else if saving {
                ui.colored_label(p.accent, t(T::Saving));
            } else if self.op_running {
                ui.colored_label(p.accent, t(T::Working));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.colored_label(p.weak, t(if overwrite { T::Overtype } else { T::InsertMode }));
                let zoom = fill(t(T::Zoom), &[&self.settings.zoom_percent().to_string()]);
                if link(ui, &zoom, t(T::ZoomReset)).clicked() {
                    self.queue.push(Cmd::ZoomReset);
                }
                let spaces = self.settings.insert_spaces;
                let kind = if spaces { T::IndentSpaces } else { T::IndentTab };
                let indent = fill(t(kind), &[&tab_width.to_string()]);
                let r = link(ui, &indent, t(T::Indentation));
                egui::Popup::menu(&r)
                    .style(theme::menu_style)
                    .show(|ui| self.indent_menu(ui));
                let encoding = encoding_name(format.encoding, format.bom);
                let r = link(ui, &encoding, t(T::Encoding));
                egui::Popup::menu(&r).style(theme::menu_style).show(|ui| {
                    let reopen = ui.add_enabled(on_disk, Button::new(t(T::ReopenEncoding)));
                    if reopen.clicked() {
                        self.open_pick(PickKind::Reopen);
                    }
                    if ui.button(t(T::ConvertEncoding)).clicked() {
                        self.open_pick(PickKind::Convert);
                    }
                });
                if link(ui, eol_name(format.eol), t(T::PickEol)).clicked() {
                    self.open_pick(PickKind::Eol);
                }
                let plain = language == rp_syntax::PLAIN_TEXT.name;
                let name = if plain { t(T::PlainText) } else { language };
                if link(ui, name, t(T::PickLanguage)).clicked() {
                    self.open_pick(PickKind::Language);
                }
                if let Some(text) = &update {
                    let label = RichText::new(text).color(p.accent);
                    let r = ui.add(Button::new(label).frame_when_inactive(false));
                    if r.on_hover_text(t(T::Updates)).clicked() {
                        self.queue.push(Cmd::Updates);
                    }
                }
            });
        });
    }

    /// Girintinin türü, genişliği ve açık belgeyi ona çevirme.
    fn indent_menu(&mut self, ui: &mut Ui) {
        let (spaces, width) = (self.settings.insert_spaces, self.settings.tab_width);
        let mut choice = |ui: &mut Ui, on: bool, text: &str| {
            let mark = if on { "✓  " } else { "      " };
            let clicked = ui.button(format!("{mark}{text}")).clicked();
            if clicked {
                self.focus_editor = true;
                ui.close();
            }
            clicked
        };
        let lang = self.lang;
        for (value, name) in [(false, T::IndentWithTab), (true, T::IndentWithSpaces)] {
            if choice(ui, spaces == value, lang.t(name)) {
                self.settings.insert_spaces = value;
            }
        }
        ui.separator();
        let mut widths = vec![2, 3, 4, 8];
        // Ayarlardan başka bir genişlik seçilmiş olabilir.
        if !widths.contains(&width) {
            widths.push(width);
            widths.sort_unstable();
        }
        for n in widths {
            let name = fill(lang.t(T::IndentWidth), &[&n.to_string()]);
            if choice(ui, width == n, &name) {
                self.settings.tab_width = n;
            }
        }
        ui.separator();
        for op in [Op::TabsToSpaces, Op::SpacesToTabs] {
            if let Some(d) = commands::find(Cmd::Op(op)) {
                self.menu_entry(ui, d, false);
            }
        }
    }
}

/// Seçili karakter sayısı; çok uzunsa bayt.
fn selected_size(s: &Snapshot, sel: &[Selection]) -> usize {
    let bytes = sel.iter().map(|r| r.range().len()).sum();
    if bytes == 0 || bytes > COUNT_LIMIT {
        return bytes;
    }
    sel.iter()
        .flat_map(|r| s.chunks(r.range()))
        .flatten()
        .filter(|b| **b & 0xC0 != 0x80)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_counts_characters() {
        let s = rp_text::Buffer::from_bytes("ağaç".into()).snapshot();
        let sel = |anchor, head| Selection { anchor, head };
        assert_eq!(selected_size(&s, &[sel(0, 6)]), 4);
        assert_eq!(selected_size(&s, &[sel(3, 1), sel(4, 6)]), 2);
        assert_eq!(selected_size(&s, &[sel(1, 1)]), 0);
    }
}
