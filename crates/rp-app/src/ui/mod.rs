//! Arayüzün yerleşimi.
mod compare_bar;
mod editor_area;
mod find_bar;
mod folder_panel;
mod menu;
pub(crate) mod overlays;
pub(crate) mod run_window;
mod settings_window;
mod sidebar_panel;
mod status;
mod tabbar;
mod toolbar;
mod tools;
mod widgets;

pub use menu::MenuKeys;

use crate::app::App;
use crate::theme;
use egui::{Frame, Margin, Panel, Stroke, Ui};

impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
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
        Panel::bottom("status")
            .frame(bar.inner_margin(Margin::symmetric(8, 0)))
            .exact_size(25.0)
            .show(ui, |ui| self.status_bar(ui));
        if self.folder.open {
            Panel::bottom("folder_search")
                .frame(bar.inner_margin(Margin::symmetric(8, 6)))
                .resizable(true)
                .default_size(230.0)
                .size_range(120.0..=700.0)
                .show(ui, |ui| self.folder_panel(ui));
        }
        if self.settings.sidebar {
            Panel::left("sidebar")
                .frame(bar.inner_margin(Margin::symmetric(4, 4)))
                .resizable(true)
                .default_size(230.0)
                .size_range(140.0..=600.0)
                .show(ui, |ui| self.sidebar_panel(ui));
        }
        if self.find.open {
            Panel::bottom("find")
                .frame(bar.inner_margin(Margin::symmetric(8, 6)))
                .show(ui, |ui| self.find_bar(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.editor_area(ui));
        let ctx = ui.ctx().clone();
        self.settings_window(&ctx);
        self.run_window(&ctx);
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
