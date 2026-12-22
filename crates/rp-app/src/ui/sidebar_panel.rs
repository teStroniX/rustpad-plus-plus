//! Çalışma klasörü ağacı.
use super::widgets::{Icon, icon_button, paint, row, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::documents::path_key;
use crate::i18n::T;
use crate::theme;
use egui::{ScrollArea, Sense, Ui, pos2, vec2};

const ROW: f32 = 22.0;

impl App {
    pub(super) fn sidebar_panel(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        let Some(root) = self.tree.root.clone() else {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.weak(self.t(T::NoFolder));
                ui.add_space(4.0);
                if ui.button(self.t(T::OpenFolder)).clicked() {
                    self.queue.push(Cmd::OpenFolder);
                }
            });
            return;
        };
        ui.horizontal(|ui| {
            let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
            ui.add_space(6.0);
            let w = (ui.available_width() - 62.0).max(0.0);
            let (rect, r) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
            text_in(ui, rect.left_center(), w, &name, 13.0, p.weak);
            r.on_hover_text(root.to_string_lossy());
            if icon_button(ui, Icon::Refresh, self.t(T::Refresh)).clicked() {
                self.tree.refresh(&self.jobs);
            }
            if icon_button(ui, Icon::Folder, self.t(T::OpenFolder)).clicked() {
                self.queue.push(Cmd::OpenFolder);
            }
        });
        if let Some(e) = self.tree.error() {
            ui.colored_label(p.error, e.text(self.lang));
            return;
        }
        if self.tree.is_loading() {
            ui.weak("…");
            return;
        }
        let rows = self.tree.rows();
        let active = self.active_path().map(|p| path_key(&p));
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().id_salt("tree").auto_shrink(false);
        area.show_rows(ui, ROW, rows.len(), |ui, range| {
            for i in range {
                let t = &rows[i];
                let on = !t.entry.is_dir && active.as_deref() == Some(&path_key(&t.entry.path));
                let (rect, r) = row(ui, ROW, on, &t.entry.name);
                let mut x = rect.left() + 9.0 + t.depth as f32 * 14.0;
                let y = rect.center().y;
                if t.entry.is_dir {
                    let arrow = if t.expanded { Icon::Down } else { Icon::Right };
                    paint(ui, arrow, pos2(x, y), 12.0, p.weak);
                }
                x += 15.0;
                let icon = if t.entry.is_dir { Icon::Folder } else { Icon::File };
                paint(ui, icon, pos2(x, y), 13.0, p.weak);
                x += 12.0;
                text_in(ui, pos2(x, y), rect.right() - x, &t.entry.name, 13.0, p.text);
                if r.clicked() {
                    clicked = Some(i);
                }
            }
        });
        if let Some(i) = clicked {
            let e = &rows[i].entry;
            if e.is_dir {
                self.tree.toggle(&e.path, &self.jobs);
            } else {
                self.open_path(e.path.clone(), None);
            }
        }
    }
}
