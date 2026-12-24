//! Arayüzün yerleşimi.
mod blame_note;
mod compare_bar;
mod complete_list;
mod editor_area;
mod filter_bar;
mod find_bar;
mod git_peek;
mod history_panel;
pub(crate) mod http_view;
pub(crate) mod json_tree;
pub(crate) mod keys_page;
mod menu;
mod open_panel;
mod outline_panel;
pub(crate) mod overlays;
pub(crate) mod preview;
pub(crate) mod quick_panel;
pub(crate) mod run_page;
mod scm_panel;
mod scroll;
mod search_panel;
pub(crate) mod settings_page;
mod side_rail;
mod sidebar_panel;
mod snippets_page;
mod status;
mod tabbar;
pub(crate) mod table;
pub(crate) mod terminal_panel;
mod toolbar;
mod tools;
mod types_page;
mod update_window;
mod widgets;

pub use menu::MenuKeys;

use crate::app::App;
use crate::theme;
use egui::{Frame, Margin, Panel, Stroke, Ui};

impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        self.quick_area = quick_panel::QuickArea::default();
        if self.settings_open {
            self.settings_page(ui);
            let ctx = ui.ctx().clone();
            self.overlays(&ctx, p);
            self.drop_hint(&ctx, p);
            return;
        }
        let bar = Frame::new().fill(p.panel);
        Panel::top("menu")
            .frame(bar.inner_margin(Margin::symmetric(6, 3)))
            .show_separator_line(false)
            .show(ui, |ui| self.menu_bar(ui));
        if self.settings.toolbar {
            Panel::top("toolbar")
                .frame(bar.inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 4,
                }))
                .show_separator_line(false)
                .show(ui, |ui| self.toolbar(ui));
        }
        if self.settings.status_bar {
            Panel::bottom("status")
                .frame(bar.inner_margin(Margin::symmetric(8, 0)))
                .exact_size(25.0)
                .show(ui, |ui| self.status_bar(ui));
        }
        // Terminalin üstünde kalan kısım simgelere yetmeyebilir; şerit bu yüzden ondan önce yerleşir.
        Panel::left("side_rail")
            .frame(bar)
            .resizable(false)
            .exact_size(side_rail::WIDTH)
            .show(ui, |ui| self.side_rail(ui));
        if self.terminals.open {
            Panel::bottom("terminal")
                .frame(bar.inner_margin(Margin {
                    left: 6,
                    right: 6,
                    top: 4,
                    bottom: 2,
                }))
                .resizable(true)
                .default_size(260.0)
                .size_range(90.0..=900.0)
                .show(ui, |ui| self.terminal_panel(ui));
        }
        if self.settings.sidebar {
            Panel::left("sidebar")
                .frame(bar.inner_margin(Margin::symmetric(4, 4)))
                .resizable(true)
                .default_size(290.0)
                .size_range(140.0..=900.0)
                .show(ui, |ui| self.sidebar_panel(ui));
        }
        if self.find.open {
            Panel::bottom("find")
                .frame(bar.inner_margin(Margin::symmetric(8, 6)))
                .show(ui, |ui| self.find_bar(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.editor_area(ui));
        let ctx = ui.ctx().clone();
        self.overlays(&ctx, p);
        self.drop_hint(&ctx, p);
    }

    /// Dosya sürüklenirken pencereyi vurgular.
    fn drop_hint(&self, ctx: &egui::Context, p: &theme::Palette) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_hint"));
        let rect = ctx.content_rect().shrink(4.0);
        ctx.layer_painter(layer)
            .rect_stroke(rect, 8.0, Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
    }
}
