//! Çalışma klasörü ağacı.
use super::widgets::{Icon, icon_button, paint, row, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::documents::path_key;
use crate::i18n::T;
use crate::settings::SidebarView;
use crate::theme;
use egui::{ScrollArea, Sense, Ui, pos2, vec2};

const ROW: f32 = 22.0;

impl App {
    pub(super) fn sidebar_panel(&mut self, ui: &mut Ui) {
        self.sidebar_title(ui);
        match self.settings.sidebar_view {
            SidebarView::Folder => {}
            SidebarView::Quick => return self.quick_panel(ui),
            SidebarView::Tabs => return self.open_panel(ui),
            SidebarView::Search => return self.search_panel(ui),
            SidebarView::Outline => return self.outline_panel(ui),
            SidebarView::Git => return self.scm_panel(ui),
        }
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
        let (mut clicked, mut terminal, mut problem, mut quick) = (None, None, None, None);
        let mut search = None;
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
                r.context_menu(|ui| {
                    theme::menu_style(ui.style_mut());
                    ui.set_min_width(190.0);
                    let path = &t.entry.path;
                    if t.entry.is_dir && ui.button(self.t(T::SearchHere)).clicked() {
                        search = Some(path.clone());
                    }
                    if ui.button(self.t(T::TerminalHere)).clicked() {
                        let dir = if t.entry.is_dir {
                            Some(&**path)
                        } else {
                            path.parent()
                        };
                        terminal = dir.map(std::path::Path::to_path_buf);
                    }
                    if ui.button(self.t(T::Reveal)).clicked()
                        && let Err(e) = crate::platform::reveal(path)
                    {
                        problem = Some(e.to_string());
                    }
                    if !t.entry.is_dir && ui.button(self.t(T::AddQuick)).clicked() {
                        quick = Some(path.clone());
                    }
                    if ui.button(self.t(T::CopyPath)).clicked() {
                        ui.ctx().copy_text(path.to_string_lossy().into_owned());
                    }
                });
                if r.clicked() {
                    clicked = Some(i);
                }
            }
        });
        if let Some(dir) = search {
            self.search_in(&dir);
        }
        if let Some(dir) = terminal {
            self.start_terminal(self.settings.terminal, &dir);
        }
        self.add_quick(quick.as_slice(), None);
        if let Some(text) = problem {
            self.toasts.error(text);
        }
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
