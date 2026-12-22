//! Kenar panelinde açık sekmelerin listesi.
use super::tabbar::{TabAction, TabInfo};
use super::widgets::{Icon, icon_at, paint, row, text_in};
use crate::app::App;
use crate::i18n::T;
use crate::settings::SidebarView;
use crate::theme;
use egui::{Id, Rect, ScrollArea, Sense, Ui, pos2, vec2};

const ROW: f32 = 22.0;

impl App {
    /// Sekmeler ya kenar panelinde ya da editörün üstünde görünür.
    pub(super) fn tabs_in_sidebar(&self) -> bool {
        self.settings.sidebar && self.settings.sidebar_view == SidebarView::Tabs
    }

    pub(super) fn open_panel(&mut self, ui: &mut Ui) {
        let panes: Vec<_> = (0..self.ws.panes.len()).map(|n| self.tab_infos(n)).collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().id_salt("open_tabs").auto_shrink(false);
        let done = area.show(ui, |ui| {
            let mut done = None;
            for (pane, tabs) in panes.iter().enumerate() {
                if panes.len() > 1 {
                    let name = [T::LeftView, T::RightView][pane.min(1)];
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                    let at = rect.left_center() + vec2(8.0, 1.0);
                    text_in(ui, at, rect.width() - 8.0, self.t(name), 12.0, theme::of(ui).weak);
                }
                if let Some(a) = self.open_rows(ui, pane, tabs) {
                    done = Some((pane, a));
                }
            }
            done
        });
        self.scroll_to_tab = false;
        if let Some((pane, action)) = done.inner {
            self.tab_action(pane, action);
        }
    }

    fn open_rows(&self, ui: &mut Ui, pane: usize, tabs: &[TabInfo]) -> Option<TabAction> {
        let p = theme::of(ui);
        let focused = self.ws.focused == pane;
        let active = self.ws.panes[pane].active;
        let mut action = None;
        let mut dragged = None;
        let mut rects = Vec::with_capacity(tabs.len());
        for (i, t) in tabs.iter().enumerate() {
            let (rect, _) = row(ui, ROW, i == active, &t.name);
            rects.push(rect);
            // Kimlik belgeye bağlı: sıralama değişince sürükleme kopmaz.
            let id = Id::unique(("open_tab", pane, self.ws.panes[pane].tabs[i].doc));
            let r = ui.interact(rect, id, Sense::click_and_drag());
            let y = rect.center().y;
            let close_rect = Rect::from_center_size(pos2(rect.right() - 13.0, y), vec2(18.0, 18.0));
            let close = ui.interact(close_rect, id.with("close"), Sense::click());
            let icon = if t.sealed { Icon::Lock } else { Icon::File };
            paint(ui, icon, pos2(rect.left() + 13.0, y), 13.0, p.weak);
            let color = if i == active && focused {
                p.text
            } else {
                p.text.gamma_multiply(0.8)
            };
            let end = close_rect.left() - 4.0;
            let x = rect.left() + 25.0;
            let used = text_in(ui, pos2(x, y), end - x, &t.name, 13.0, color);
            // Aynı adlı dosyalar klasörleriyle ayırt edilir.
            let same = tabs.iter().filter(|o| o.name == t.name).count() > 1;
            if let Some(dir) = t.dir.as_deref().filter(|_| same) {
                let x = x + used + 8.0;
                text_in(ui, pos2(x, y), end - x, dir, 11.0, p.weak);
            }
            if r.hovered() || close.hovered() {
                icon_at(ui, close_rect, &close, Icon::Close, self.t(T::CloseTab));
            } else if t.dirty {
                paint(ui, Icon::Dot, close_rect.center(), 16.0, p.accent);
            } else if t.loading {
                paint(ui, Icon::More, close_rect.center(), 14.0, p.weak);
            }
            if i == active && focused && self.scroll_to_tab {
                r.scroll_to_me(None);
            }
            if close.clicked() || r.middle_clicked() || close.middle_clicked() {
                action = Some(TabAction::Close(i));
            } else if r.clicked() || r.drag_started() {
                action = Some(TabAction::Activate(i));
            }
            if r.dragged() {
                dragged = Some(i);
            }
            r.context_menu(|ui| action = self.tab_menu(ui, pane, i, t.sealed).or(action.take()));
            if !r.dragged() {
                r.on_hover_text(&t.tip);
            }
        }
        if let (Some(from), Some(pos)) = (dragged, ui.ctx().pointer_interact_pos()) {
            let others = rects.iter().enumerate().filter(|(i, _)| *i != from);
            let to = others.filter(|(_, r)| pos.y > r.center().y).count();
            if to != from {
                action = Some(TabAction::Move(from, to));
            }
        }
        action
    }
}
