//! Bölmeler, uyarı şeridi ve editör görünümleri.
use crate::app::App;
use crate::commands::{self, Cmd};
use crate::documents::{DiskAlert, DocId};
use crate::i18n::T;
use crate::macros::{Step, recordable};
use crate::prompts::Prompt;
use crate::theme;
use crate::ui::preview::Mode;
use egui::{CursorIcon, Frame, Id, Margin, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use rp_editor::Command;
use rp_ops::Op;

impl App {
    pub(super) fn editor_area(&mut self, ui: &mut Ui) {
        self.refresh_search(ui);
        self.refresh_compare(ui.ctx());
        if self.is_comparing() {
            self.compare_bar(ui);
        }
        let full = ui.available_rect_before_wrap();
        if self.ws.panes.len() < 2 {
            self.pane(ui, 0, full);
            return;
        }
        let x = full.left() + full.width() * self.ws.ratio;
        let left = Rect::from_min_max(full.min, pos2(x - 1.0, full.bottom()));
        let right = Rect::from_min_max(pos2(x + 1.0, full.top()), full.max);
        self.pane(ui, 0, left);
        // İlk bölme kapanmış olabilir.
        if self.ws.panes.len() > 1 {
            self.pane(ui, 1, right);
        }
        let p = theme::of(ui);
        let grab = Rect::from_center_size(pos2(x, full.center().y), vec2(8.0, full.height()));
        let r = ui
            .interact(grab, Id::unique("split_handle"), Sense::click_and_drag())
            .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        let color = if r.hovered() || r.dragged() {
            p.accent
        } else {
            p.border
        };
        ui.painter().vline(x, full.y_range(), Stroke::new(2.0, color));
        if let (true, Some(pos)) = (r.dragged(), r.interact_pointer_pos()) {
            self.ws.ratio = ((pos.x - full.left()) / full.width().max(1.0)).clamp(0.15, 0.85);
        }
        if r.double_clicked() {
            self.ws.ratio = 0.5;
        }
    }

    /// Arama sonuçlarını etkin belgenin son haline göre tazeler.
    fn refresh_search(&mut self, ui: &Ui) {
        // "Seçimde ara" aralığı, seçildiği belgeden ayrılınca kapanır.
        if self.find.bounds_doc != self.ws.active_id() {
            self.find.bounds = None;
        }
        let Some(d) = self.ws.active_doc().filter(|d| !d.loading) else {
            return;
        };
        let (key, s) = (d.key(), d.buffer.snapshot());
        if let Some(wait) = self.find.refresh(&self.jobs, key, &s) {
            ui.ctx().request_repaint_after(wait);
        }
    }

    fn pane(&mut self, ui: &mut Ui, pane: usize, rect: Rect) {
        ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(("pane", pane)), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 0.0;
            if !self.tabs_in_sidebar() {
                self.tab_bar(ui, pane);
            } else if self.ws.panes.len() > 1 {
                // Etkin bölmeyi sekme çubuğu yerine ince bir çizgi gösterir.
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
                if self.ws.focused == pane {
                    ui.painter().rect_filled(line, 0.0, theme::of(ui).accent);
                }
            }
            // Sekme çubuğundaki işlem bölmeyi kaldırmış olabilir.
            let active = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
            let Some(id) = active.map(|t| t.doc) else {
                return;
            };
            self.alert_bar(ui, id);
            self.filter_bar(ui, pane);
            let mode = self.preview_bar(ui, pane, id);
            // Kip düğmesi başka belgeye dokunmaz ama sekme bu arada kapanmış olabilir.
            if mode == Mode::Edit {
                self.editor(ui, pane, id);
                return;
            }
            let rect = ui.available_rect_before_wrap();
            let mut right = rect;
            if mode == Mode::Both {
                let x = rect.center().x.round();
                right.min.x = x + 1.0;
                let left = UiBuilder::new().max_rect(rect.with_max_x(x));
                ui.scope_builder(left.id_salt("source"), |ui| self.editor(ui, pane, id));
                let line = Stroke::new(1.0, theme::of(ui).border);
                ui.painter().vline(x + 0.5, rect.y_range(), line);
            }
            let right = UiBuilder::new().max_rect(right).id_salt("preview");
            ui.scope_builder(right, |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                self.preview(ui, pane, id, mode);
            });
        });
    }

    fn alert_bar(&mut self, ui: &mut Ui, id: DocId) {
        let doc = &self.ws.docs[&id];
        let Some(alert) = doc.alert else { return };
        // Aynı seçenekler o sırada pencerede soruluyor.
        if matches!(self.prompts.front(), Some(Prompt::Changed { doc }) if *doc == id) {
            return;
        }
        let dirty = doc.is_dirty();
        let text = match alert {
            DiskAlert::Deleted => T::AlertDeleted,
            DiskAlert::Changed(_) if dirty => T::AlertChangedDirty,
            DiskAlert::Changed(_) => T::AlertChanged,
        };
        let p = theme::of(ui);
        Frame::new()
            .fill(p.raised)
            .stroke(Stroke::new(1.0, p.border))
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(p.warn, self.t(text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(self.t(T::KeepMine)).clicked() {
                            self.keep_mine(id);
                        }
                        if alert != DiskAlert::Deleted {
                            let label = if dirty { T::ReloadDiscard } else { T::Reload };
                            if ui.button(self.t(label)).clicked() {
                                self.reload(id, None);
                            }
                        }
                    });
                });
            });
    }

    fn editor(&mut self, ui: &mut Ui, pane: usize, id: DocId) {
        let p = theme::of(ui);
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, p.base);
        let modal = self.has_modal();
        if !modal {
            self.completion_keys(ui, pane);
            self.snippet_keys(ui, pane);
        }
        let mut options = self.editor_options(&self.ws.docs[&id]);
        let diff = self.compare_layer(pane);
        // Satırlar ancak kaydırılmadan karşılıklı durabilir.
        options.word_wrap &= !self.is_comparing();
        let theme = &theme::current(ui).editor;
        let Some(doc) = self.ws.docs.get_mut(&id) else {
            return;
        };
        if doc.loading && !doc.opened {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                self.lang.t(T::Opening),
                egui::FontId::proportional(14.0),
                p.weak,
            );
            return;
        }
        let tabs = self.ws.panes.get_mut(pane);
        let Some(tab) = tabs.and_then(|p| p.tabs.get_mut(p.active)) else {
            return;
        };
        tab.resolve_goto(doc, options.tab_width);
        if let Some(f) = &mut tab.filter {
            options.read_only = true;
            f.refresh(&self.jobs, doc, &mut tab.view);
            if f.is_empty() {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    self.lang.t(T::NoMatches),
                    egui::FontId::proportional(14.0),
                    p.weak,
                );
                return;
            }
        }
        let version = self.find.highlight_version(id);
        if tab.matches_seen != version {
            tab.matches_seen = version;
            tab.view.matches = if version == 0 {
                vec![]
            } else {
                self.find.highlights(pane)
            };
        }
        let sel = tab.view.primary().range();
        let i = tab.view.matches.partition_point(|m| m.start < sel.start);
        tab.view.active_match = (tab.view.matches.get(i) == Some(&sel)).then_some(i);

        if self.focus_editor && self.ws.focused == pane && !modal {
            self.focus_editor = false;
            tab.view.request_focus();
        }
        tab.view.set_diff(diff);
        let key = doc.key();
        if !doc.buffer.snapshot().index_ready() {
            // İndeks ilerlemesi ve yeni satırlar görünsün.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        options.read_only |= self.macros.playing.is_some();
        tab.view.record_input(self.macros.recording.is_some());
        let builder = UiBuilder::new().max_rect(rect).id_salt(("editor", pane, id.0));
        let resp = ui
            .scope_builder(builder, |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                tab.view.ui(ui, &mut doc.buffer, &mut doc.hl, theme, &options)
            })
            .inner;
        for e in tab.view.take_recorded() {
            if recordable(&e) {
                self.macros.record(Step::Input(e));
            }
        }
        let deferred = tab.view.take_deferred();
        if self.find.highlight_version(id) != 0 {
            let (key, s) = (doc.key(), doc.buffer.snapshot());
            self.find
                .look_at(&self.jobs, pane, key, &s, tab.view.visible_ranges());
        }
        self.after_edit(pane, key);
        self.sync_compare(ui);
        self.run_deferred(deferred);
        self.track_completion(pane, id, &resp);
        self.completion_list(ui, pane);
        self.blame_note(ui, pane, id, rect);
        if let Some(line) = resp.change {
            self.ws.focused = pane;
            self.open_change(line);
        }
        if resp.rejected {
            self.edit_error(&rp_text::EditError::NotReady);
        }
        if resp.zoom_steps != 0 {
            self.zoom(resp.zoom_steps);
        }
        if resp.focused {
            self.snippets.focused = Some(pane);
        } else if self.snippets.focused == Some(pane) {
            self.snippets.focused = None;
        }
        if resp.focused {
            self.editor_focused = ui.memory(|m| m.focused());
        }
        if resp.focused && !self.focus_editor {
            self.ws.focused = pane;
        }
        if let Some(r) = resp.response {
            r.context_menu(|ui| self.editor_menu(ui));
        }
    }

    /// Karşılaştırılan iki görünümü birlikte kaydırır.
    fn sync_compare(&mut self, ui: &Ui) {
        if !self.is_comparing() {
            return;
        }
        let Some(c) = &mut self.compare else { return };
        let [a, b] = &mut self.ws.panes[..] else { return };
        let (Some(a), Some(b)) = (a.tabs.get_mut(a.active), b.tabs.get_mut(b.active)) else {
            return;
        };
        let [sa, sb] = [a.doc, b.doc].map(|d| self.ws.docs[&d].buffer.snapshot());
        let views = [(&mut a.view, &sa), (&mut b.view, &sb)];
        if rp_editor::sync_scroll(views, self.ws.focused, &mut c.scroll) {
            ui.ctx().request_repaint();
        }
    }

    fn editor_menu(&mut self, ui: &mut Ui) {
        theme::menu_style(ui.style_mut());
        ui.set_min_width(230.0);
        for (cmd, sep) in [
            (Cmd::Edit(Command::Cut), false),
            (Cmd::Edit(Command::Copy), false),
            (Cmd::Paste, false),
            (Cmd::Edit(Command::SelectAll), false),
            (Cmd::Op(Op::Upper), true),
            (Cmd::Op(Op::Lower), false),
            (Cmd::Op(Op::ToggleLineComment), true),
            (Cmd::FileHistory, true),
            (Cmd::LineCommit, false),
        ] {
            // Depoda olmayan dosyada Git satırları görünmez.
            if matches!(cmd, Cmd::FileHistory | Cmd::LineCommit) && !self.has_commit_text() {
                continue;
            }
            if let Some(d) = commands::find(cmd) {
                self.menu_entry(ui, d, sep);
            }
        }
    }
}
