//! Git panelinde geçmiş: commit'ler ve değiştirdikleri dosyalar.
use super::widgets::{Icon, icon_at, icon_button, paint, row, text_in};
use crate::app::App;
use crate::history::{Changed, Commit, short};
use crate::i18n::T;
use crate::theme;
use egui::{Align2, FontId, Label, Rect, ScrollArea, Sense, Ui, pos2, vec2};

const COMMIT: f32 = 40.0;
const FILE: f32 = 22.0;
/// İpucunda gösterilen en çok ileti satırı.
const MAX_LINES: usize = 20;

enum Click {
    Toggle(usize),
    /// Commit'in dosyada yaptığı.
    Change(usize, Changed),
    /// Dosyanın o commit'teki hali ile bugünkü hali.
    Today(usize, Changed),
    Copy(String),
}

impl App {
    /// Değişiklikler ve geçmiş arasında geçiş.
    pub(super) fn scm_tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (open, name) in [(false, T::GitChanges), (true, T::GitHistory)] {
                if ui
                    .selectable_label(self.history.open == open, self.t(name))
                    .clicked()
                {
                    self.history.open = open;
                    self.history.file = None;
                }
            }
        });
    }

    pub(super) fn history_panel(&mut self, ui: &mut Ui) {
        let p = theme::of(ui);
        if let Some(f) = self.history.file.clone() {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, self.t(T::HistoryAll)).clicked() {
                        self.history.file = None;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let name = f.rsplit('/').next().unwrap_or(&f);
                        ui.add(Label::new(egui::RichText::new(name).strong()).truncate())
                            .on_hover_text(&f);
                    });
                });
            });
        }
        if let Some(e) = &self.history.error {
            let text = self.git_fail_text(e);
            ui.add(Label::new(egui::RichText::new(text).color(p.error)).wrap());
        }
        let commits = self.history.commits.clone();
        if commits.is_empty() {
            if self.history.loading {
                ui.weak(self.t(T::OutlineWorking));
            } else if self.history.error.is_none() {
                ui.weak(self.t(T::HistoryEmpty));
            }
            return;
        }
        let by_file = self.history.file.is_some();
        let expanded = self.history.expanded.clone().filter(|_| !by_file);
        let at = expanded
            .as_ref()
            .and_then(|e| commits.iter().position(|c| c.hash == e.0));
        let files = expanded.and_then(|e| e.1);
        // Dosyalar gelene dek tek satırlık yer durur.
        let extra = at.map_or(0, |_| files.as_ref().map_or(1, |f| f.len().max(1)));
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut click = None;
        let mut bottom = false;
        ScrollArea::vertical()
            .id_salt(("history", &self.history.file))
            .auto_shrink(false)
            .show_viewport(ui, |ui, view| {
                let total = commits.len() as f32 * COMMIT + extra as f32 * FILE;
                ui.set_height(total);
                ui.set_width(ui.available_width());
                let (origin, width) = (ui.max_rect().min, ui.available_width());
                bottom = view.bottom() > total - COMMIT * 5.0;
                let place = |y: f32, h: f32| Rect::from_min_size(origin + vec2(0.0, y), vec2(width, h));
                let shown = |y: f32, h: f32| y < view.bottom() && y + h > view.top();
                // Açılmış commit'ten sonrakiler dosya satırları kadar aşağıdadır.
                let top = |i: usize| {
                    let below = at.is_some_and(|a| i > a);
                    i as f32 * COMMIT + if below { extra as f32 * FILE } else { 0.0 }
                };
                let first = (0..commits.len()).position(|i| top(i) + COMMIT > view.top());
                let first = first.unwrap_or(commits.len());
                for (i, c) in commits.iter().enumerate().skip(first) {
                    if !shown(top(i), COMMIT) {
                        break;
                    }
                    let open = (!by_file).then_some(at == Some(i));
                    let r = ui.scope_builder(egui::UiBuilder::new().max_rect(place(top(i), COMMIT)), |ui| {
                        self.history_commit(ui, i, c, open)
                    });
                    click = r.inner.or(click.take());
                }
                let Some(a) = at else { return };
                for k in 0..extra {
                    let y = (a + 1) as f32 * COMMIT + k as f32 * FILE;
                    if !shown(y, FILE) {
                        continue;
                    }
                    let rect = place(y, FILE);
                    match files.as_ref().map(|f| f.get(k)) {
                        Some(Some(f)) => {
                            let b = egui::UiBuilder::new().max_rect(rect);
                            let r = ui.scope_builder(b, |ui| self.history_file(ui, a, f));
                            click = r.inner.or(click.take());
                        }
                        other => {
                            let none = other.is_some();
                            let text = self.t(if none {
                                T::HistoryNoFiles
                            } else {
                                T::OutlineWorking
                            });
                            let at = rect.left_center() + vec2(26.0, 0.0);
                            text_in(ui, at, rect.width() - 30.0, text, 12.5, p.weak);
                        }
                    }
                }
            });
        if bottom {
            self.more_history();
        }
        match click {
            Some(Click::Toggle(i)) => self.toggle_commit(&commits[i]),
            Some(Click::Change(i, f)) => self.show_commit_change(&commits[i], &f),
            Some(Click::Today(i, f)) => {
                // Dosya geçmişinde bugünkü yol bellidir; ad sonradan değişmiş olabilir.
                let now = self.history.file.clone().unwrap_or_else(|| f.path.clone());
                match self.today(&now) {
                    Some(file) => self.compare_with_today(&commits[i].hash, &f.path, file),
                    None => self.toasts.info(self.t(T::VersionGone)),
                }
            }
            Some(Click::Copy(text)) => ui.ctx().copy_text(text),
            None => {}
        }
    }

    /// `open`: dosyaları açık mı; dosya geçmişinde açılmaz.
    fn history_commit(&self, ui: &mut Ui, i: usize, c: &Commit, open: Option<bool>) -> Option<Click> {
        let p = theme::of(ui);
        let (rect, r) = row(ui, COMMIT, open == Some(true), c.title());
        let mut left = rect.left() + 6.0;
        if let Some(open) = open {
            let icon = if open { Icon::Down } else { Icon::Right };
            paint(ui, icon, pos2(left + 6.0, rect.top() + 13.0), 12.0, p.weak);
            left += 18.0;
        }
        // Birleştirme commit'inde dosyanın değişikliği yazmaz; yol yine de bilinir.
        let file = self.history.file.as_ref().map(|now| {
            c.file.clone().unwrap_or_else(|| Changed {
                sign: 'M',
                path: now.clone(),
                from: None,
            })
        });
        let mut right = rect.right() - 6.0;
        let mut tool = None;
        if let Some(f) = file.clone().filter(|_| ui.rect_contains_pointer(rect)) {
            let b = Rect::from_center_size(pos2(right - 11.0, rect.center().y), vec2(22.0, 22.0));
            let t = ui.interact(b, r.id.with("change"), Sense::click());
            icon_at(ui, b, &t, Icon::Compare, self.t(T::CommitChange));
            if t.on_hover_text(self.t(T::CommitChange)).clicked() {
                tool = Some(Click::Change(i, f));
            }
            right -= 26.0;
        }
        let width = right - left;
        text_in(ui, pos2(left, rect.top() + 13.0), width, c.title(), 13.0, p.text);
        let by = format!("{}, {}", c.author, self.ago(c.time));
        let y = rect.top() + 29.0;
        let w = text_in(ui, pos2(left, y), width, &by, 11.5, p.weak);
        if !c.refs.is_empty() {
            let at = pos2(left + w + 8.0, y);
            text_in(ui, at, width - w - 8.0, &c.refs, 11.5, p.accent);
        }
        let mut click = None;
        r.context_menu(|ui| {
            let mut item = |ui: &mut Ui, name, c| {
                if ui.button(self.t(name)).clicked() {
                    click = Some(c);
                    ui.close();
                }
            };
            if let Some(f) = &file {
                item(ui, T::CompareToday, Click::Today(i, f.clone()));
                item(ui, T::CommitChange, Click::Change(i, f.clone()));
                ui.separator();
            }
            item(ui, T::CopyCommitId, Click::Copy(c.hash.clone()));
            item(ui, T::CopyCommitMessage, Click::Copy(c.message.clone()));
        });
        let r = r.on_hover_ui(|ui| {
            let mut lines = c.message.lines();
            let text: Vec<_> = lines.by_ref().take(MAX_LINES).collect();
            ui.label(text.join("\n"));
            if lines.next().is_some() {
                ui.label("…");
            }
            ui.add_space(4.0);
            ui.weak(format!("{}  {}  {}", c.author, c.date, short(&c.hash)));
        });
        if tool.is_none() && r.clicked() {
            return Some(match file {
                // Silindiği commit'te karşılaştırılacak hali yoktur.
                Some(f) if f.sign == 'D' => Click::Change(i, f),
                Some(f) => Click::Today(i, f),
                None => Click::Toggle(i),
            });
        }
        tool.or(click)
    }

    fn history_file(&self, ui: &mut Ui, i: usize, f: &Changed) -> Option<Click> {
        let p = theme::of(ui);
        let (rect, r) = row(ui, FILE, false, &f.path);
        let ticks = &theme::current(ui).editor.diff.ticks;
        let color = match f.sign {
            'D' => p.error,
            'A' => ticks[0],
            _ => ticks[2],
        };
        let y = rect.center().y;
        let font = FontId::monospace(12.0);
        let sign = pos2(rect.right() - 11.0, y);
        ui.painter()
            .text(sign, Align2::CENTER_CENTER, f.sign, font, color);
        let mut right = rect.right() - 22.0;
        let mut click = None;
        if f.sign != 'D' && ui.rect_contains_pointer(rect) {
            let b = Rect::from_center_size(pos2(right - 10.0, y), vec2(20.0, 20.0));
            let t = ui.interact(b, r.id.with("today"), Sense::click());
            icon_at(ui, b, &t, Icon::Compare, self.t(T::CompareToday));
            if t.on_hover_text(self.t(T::CompareToday)).clicked() {
                click = Some(Click::Today(i, f.clone()));
            }
            right -= 24.0;
        }
        let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
        let left = rect.left() + 26.0;
        let w = text_in(ui, pos2(left, y), right - left, name, 13.0, p.text);
        let left = left + w + 6.0;
        text_in(ui, pos2(left, y), right - left, dir, 11.5, p.weak);
        let r = r.on_hover_text(match &f.from {
            Some(from) => format!("{from} → {}", f.path),
            None => f.path.clone(),
        });
        if click.is_none() && r.clicked() {
            return Some(Click::Change(i, f.clone()));
        }
        click
    }
}
