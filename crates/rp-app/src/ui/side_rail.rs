//! Pencerenin solundaki simge şeridi: kenar panelinin görünümleri.
use super::tools::{Tool, paint};
use super::widgets::{Icon, icon_button};
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::i18n::T;
use crate::settings::SidebarView;
use crate::theme;
use egui::{Rect, Role, Sense, Tooltip, Ui, WidgetInfo, pos2, vec2};

/// Şeridin genişliği.
pub const WIDTH: f32 = 44.0;
const BUTTON: f32 = 42.0;
const ICON: f32 = 22.0;

const VIEWS: [(SidebarView, T, Cmd, Tool); 6] = [
    (SidebarView::Folder, T::FolderTab, Cmd::Sidebar, Tool::Files),
    (SidebarView::Search, T::SearchTab, Cmd::FindInFolder, Tool::Find),
    (SidebarView::Git, T::SubGit, Cmd::GitPanel, Tool::Branch),
    (SidebarView::Outline, T::OutlineTab, Cmd::Outline, Tool::Outline),
    (SidebarView::Quick, T::QuickAccess, Cmd::QuickAccess, Tool::Star),
    (SidebarView::Tabs, T::TabsTab, Cmd::OpenTabs, Tool::Tabs),
];

impl App {
    /// Simgeye tıklamak görünümü açar; açık olanınki paneli kapatır.
    pub(super) fn side_rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let p = theme::of(ui);
        for (view, name, cmd, icon) in VIEWS {
            let on = self.settings.sidebar && self.settings.sidebar_view == view;
            let (rect, r) = ui.allocate_exact_size(vec2(WIDTH, BUTTON), Sense::CLICK);
            let keys = commands::find(cmd).map(|d| d.shortcut_text()).unwrap_or_default();
            let name = if keys.is_empty() {
                self.t(name).to_owned()
            } else {
                format!("{} ({keys})", self.t(name))
            };
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
            let color = if on || r.hovered() { p.text } else { p.weak };
            paint(ui, icon, rect.center(), ICON, color);
            if on {
                let mark = Rect::from_min_max(rect.min, pos2(rect.left() + 2.0, rect.bottom()));
                ui.painter().rect_filled(mark, 0.0, p.accent);
            }
            if r.clicked() {
                if on {
                    self.settings.sidebar = false;
                    self.focus_editor = true;
                } else {
                    self.queue.push(cmd);
                }
            }
            // İpucu alttaki simgeyi örtmesin.
            let mut tip = Tooltip::for_enabled(&r);
            tip.popup = tip.popup.align(egui::RectAlign::RIGHT);
            tip.show(|ui| ui.label(name));
        }
    }

    /// Görünümün adı ve düğmesi. Klasör ağacının kendi başlığı vardır.
    pub(super) fn sidebar_title(&mut self, ui: &mut Ui) {
        let view = self.settings.sidebar_view;
        if view == SidebarView::Folder {
            return;
        }
        let Some((_, name, ..)) = VIEWS.iter().find(|v| v.0 == view) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.set_height(24.0);
            ui.add_space(6.0);
            ui.weak(self.t(*name));
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| match view {
                    SidebarView::Quick => self.quick_add_button(ui),
                    SidebarView::Tabs if icon_button(ui, Icon::Plus, self.t(T::New)).clicked() => {
                        self.queue.push(Cmd::New);
                    }
                    _ => {}
                },
            );
        });
    }
}
