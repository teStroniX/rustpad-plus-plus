//! Sekme çubuğu: kaydırma, sürükleyerek sıralama, orta tuşla kapatma, bağlam menüsü.
use super::widgets::{Icon, icon_at, icon_button, paint, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::i18n::T;
use crate::theme;
use egui::{Align, Id, Rect, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};

const HEIGHT: f32 = 33.0;
const MAX_WIDTH: f32 = 240.0;
/// Kilit simgesinin yeri.
const LOCK: f32 = 15.0;

pub(super) enum TabAction {
    Activate(usize),
    Close(usize),
    Move(usize, usize),
    /// Sekmeyi etkinleştirip komutu çalıştırır.
    Run(usize, Cmd),
}

pub(super) struct TabInfo {
    pub name: String,
    pub tip: String,
    /// İçinde bulunduğu klasörün adı.
    pub dir: Option<String>,
    pub dirty: bool,
    pub loading: bool,
    pub sealed: bool,
}

impl App {
    pub(super) fn tab_bar(&mut self, ui: &mut Ui, pane: usize) {
        let p = theme::of(ui);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, p.panel);
        let bottom = Stroke::new(1.0, p.border);
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, bottom);

        let tabs = self.tab_infos(pane);
        let active = self.ws.panes[pane].active;
        let focused = self.ws.focused == pane;
        let reveal = focused && self.scroll_to_tab;

        let buttons = 54.0;
        let area = Rect::from_min_max(bar.min, pos2(bar.right() - buttons, bar.bottom()));
        let mut action = None;
        ui.scope_builder(UiBuilder::new().max_rect(area).id_salt(("tabs", pane)), |ui| {
            ScrollArea::horizontal()
                .id_salt("scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.horizontal(|ui| {
                        action = self.tabs(ui, pane, &tabs, active, focused, reveal);
                    });
                });
        });
        if reveal {
            self.scroll_to_tab = false;
        }

        let right = Rect::from_min_max(pos2(area.right(), bar.top() + 4.0), bar.max);
        ui.scope_builder(
            UiBuilder::new().max_rect(right).id_salt(("tab_buttons", pane)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                ui.horizontal(|ui| {
                    if icon_button(ui, Icon::Plus, self.t(T::New)).clicked() {
                        self.ws.focused = pane;
                        self.queue.push(Cmd::New);
                    }
                    let list = icon_button(ui, Icon::Down, self.t(T::OpenTabs));
                    egui::Popup::menu(&list).style(theme::menu_style).show(|ui| {
                        // Menü, sekme azken aldığı boyda kalmasın.
                        let height = (ui.ctx().content_rect().height() - 120.0).clamp(80.0, 420.0);
                        let area = ScrollArea::vertical()
                            .max_height(height)
                            .min_scrolled_height(height);
                        area.show(ui, |ui| {
                            for (i, t) in tabs.iter().enumerate() {
                                let b = egui::Button::selectable(i == active, t.name.as_str());
                                if ui.add(b).on_hover_text(&t.tip).clicked() {
                                    action = Some(TabAction::Activate(i));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            },
        );

        if let Some(a) = action {
            self.tab_action(pane, a);
        }
    }

    pub(super) fn tab_infos(&self, pane: usize) -> Vec<TabInfo> {
        self.ws.panes[pane]
            .tabs
            .iter()
            .map(|t| {
                let d = &self.ws.docs[&t.doc];
                let name = self.doc_name(d);
                TabInfo {
                    tip: d
                        .path
                        .as_ref()
                        .map_or_else(|| name.clone(), |p| p.to_string_lossy().into_owned()),
                    dir: d.path.as_ref().and_then(|p| {
                        let dir = p.parent()?.file_name()?;
                        Some(dir.to_string_lossy().into_owned())
                    }),
                    name,
                    dirty: d.is_dirty(),
                    loading: d.loading,
                    sealed: d.secret.is_some() || d.locked,
                }
            })
            .collect()
    }

    pub(super) fn tab_action(&mut self, pane: usize, action: TabAction) {
        match action {
            TabAction::Activate(i) => self.activate(pane, i),
            TabAction::Close(i) => self.request_close(pane, i),
            TabAction::Move(a, b) => self.ws.move_tab(pane, a, b),
            TabAction::Run(i, c) => {
                self.activate(pane, i);
                self.queue.push(c);
            }
        }
    }

    fn activate(&mut self, pane: usize, index: usize) {
        self.ws.focused = pane;
        self.ws.panes[pane].active = index;
        self.show_active();
    }

    fn tabs(
        &self,
        ui: &mut Ui,
        pane: usize,
        tabs: &[TabInfo],
        active: usize,
        focused: bool,
        reveal: bool,
    ) -> Option<TabAction> {
        let p = theme::of(ui);
        let mut action = None;
        let mut rects = Vec::with_capacity(tabs.len());
        let mut dragged = None;
        for (i, t) in tabs.iter().enumerate() {
            let is_active = i == active;
            let font = egui::FontId::proportional(13.0);
            let text_w = ui.painter().layout_no_wrap(t.name.clone(), font, p.text).size().x;
            let lock = if t.sealed { LOCK } else { 0.0 };
            let width = (text_w + 46.0 + lock).clamp(90.0, MAX_WIDTH);
            let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
            rects.push(rect);
            // Kimlik belgeye bağlı: sıralama değişince sürükleme kopmaz.
            let id = Id::unique(("tab", pane, self.ws.panes[pane].tabs[i].doc));
            let r = ui.interact(rect, id, Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, &t.name));
            let close_rect =
                Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
            let close = ui.interact(close_rect, id.with("close"), Sense::click());
            let hovered = r.hovered() || close.hovered();

            if is_active {
                let g = ui.painter();
                g.rect_filled(rect, 0.0, p.base);
                let line = if focused { p.accent } else { p.weak };
                g.hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, line));
            } else if hovered {
                ui.painter()
                    .rect_filled(rect.with_max_y(rect.bottom() - 1.0), 0.0, p.hover);
            }
            let sep = Stroke::new(1.0, p.border);
            ui.painter().vline(rect.right() - 0.5, rect.y_range(), sep);

            let color = if is_active { p.text } else { p.weak };
            let left = pos2(rect.left() + 13.0, rect.center().y);
            let lock = if t.sealed { LOCK } else { 0.0 };
            if t.sealed {
                paint(ui, Icon::Lock, left + vec2(5.0, 0.0), 13.0, color);
            }
            text_in(
                ui,
                left + vec2(lock, 0.0),
                width - 44.0 - lock,
                &t.name,
                13.0,
                color,
            );
            if hovered || (is_active && !t.dirty && !t.loading) {
                icon_at(ui, close_rect, &close, Icon::Close, self.t(T::CloseTab));
            } else if t.dirty {
                paint(ui, Icon::Dot, close_rect.center(), 16.0, p.accent);
            } else if t.loading {
                paint(ui, Icon::More, close_rect.center(), 14.0, p.weak);
            }

            if reveal && is_active {
                r.scroll_to_me(Some(Align::Center));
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
        // Sürüklenen sekme komşusunun ortasını geçince yer değiştirir.
        if let (Some(from), Some(pos)) = (dragged, ui.ctx().pointer_interact_pos()) {
            let to = rects
                .iter()
                .enumerate()
                .filter(|(i, r)| *i != from && pos.x > r.center().x)
                .count();
            if to != from {
                action = Some(TabAction::Move(from, to));
            }
        }
        action
    }

    /// Sekmenin sağ tık menüsü.
    pub(super) fn tab_menu(&self, ui: &mut Ui, pane: usize, i: usize, sealed: bool) -> Option<TabAction> {
        let mut action = None;
        theme::menu_style(ui.style_mut());
        ui.set_min_width(210.0);
        for (cmd, label, sep) in [
            (Cmd::CloseTab, T::CloseTab, false),
            (Cmd::CloseOthers, T::CloseOthers, false),
            (Cmd::CloseAll, T::CloseAll, false),
            (Cmd::Save, T::Save, true),
            (Cmd::SaveAs, T::SaveAs, false),
            (Cmd::Rename, T::RenameFile, true),
            (Cmd::CopyPath, T::CopyPath, false),
            (Cmd::Reveal, T::Reveal, false),
            (Cmd::NewTerminal, T::NewTerminal, false),
            (Cmd::AddQuick, T::AddQuick, true),
            if sealed {
                (Cmd::Decrypt, T::Decrypt, false)
            } else {
                (Cmd::Encrypt, T::Encrypt, false)
            },
            (Cmd::MoveToOtherView, T::MoveToOtherView, true),
            (Cmd::Split, T::Split, false),
        ] {
            if sep {
                ui.separator();
            }
            let doc = &self.ws.docs[&self.ws.panes[pane].tabs[i].doc];
            let on = match cmd {
                Cmd::CopyPath | Cmd::NewTerminal | Cmd::AddQuick => doc.path.is_some(),
                Cmd::Rename => self.can_rename(doc.id),
                Cmd::Reveal => doc.stamp.is_some(),
                Cmd::Encrypt | Cmd::Decrypt => doc.stamp.is_some() && !doc.loading,
                _ => true,
            };
            if ui.add_enabled(on, egui::Button::new(self.t(label))).clicked() {
                action = Some(TabAction::Run(i, cmd));
                ui.close();
            }
        }
        action
    }
}
