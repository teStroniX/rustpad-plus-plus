//! Kenar panelinde Git: dal, commit iletisi, değişen dosyalar.
use super::widgets::{Icon, icon_at, icon_button, primary_button, row, text_in};
use crate::app::App;
use crate::commands::Cmd;
use crate::i18n::{T, fill, number};
use crate::prompts::Prompt;
use crate::scm::{Act, Area, Entry, Fail, Ongoing, Status};
use crate::theme;
use egui::{
    Align, Align2, Button, FontId, Frame, Id, Key, Label, Layout, Modifiers, Popup, Rect, RichText,
    ScrollArea, Sense, TextEdit, Ui, pos2, vec2,
};

const ROW: f32 = 22.0;

/// Listede tıklananlar; çizim bitince uygulanır.
enum Click {
    Open(String, bool),
    Do(Act),
    Ask(Prompt),
}

enum Row<'a> {
    Head(Area, usize),
    File(&'a Entry),
}

/// Satırın üstüne gelince çıkan düğme.
type Tool = (Icon, T, Click);

fn message_id() -> Id {
    Id::unique("git_message")
}

fn discard(entries: &[&Entry], one: bool) -> Option<Click> {
    // Toplu işlemde yeni dosyalar silinmez.
    let new = |e: &&&Entry| e.sign == 'U';
    let tracked: Vec<_> = entries
        .iter()
        .filter(|e| !new(e))
        .map(|e| e.path.clone())
        .collect();
    let untracked = entries.iter().filter(|e| one && new(e) && !e.is_dir());
    let untracked: Vec<_> = untracked.map(|e| e.path.clone()).collect();
    if tracked.is_empty() && untracked.is_empty() {
        return None;
    }
    Some(Click::Ask(Prompt::GitDiscard {
        one: one.then(|| entries[0].path.clone()),
        deletes: !untracked.is_empty(),
        act: Act::Discard { tracked, untracked },
    }))
}

impl App {
    pub(super) fn scm_panel(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing = vec2(4.0, 5.0);
        if self.scm.root.is_none() {
            self.scm_no_repo(ui);
            self.scm_error(ui);
            return;
        }
        // Çizim sürerken panelin öteki alanları değişebilsin.
        let status = match self.scm.status.clone() {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                ui.add(Label::new(self.git_fail_text(&e)).wrap());
                return;
            }
            None => return drop(ui.weak(self.t(T::OutlineWorking))),
        };
        self.scm_branch(ui, &status);
        self.scm_remote(ui, &status);
        self.scm_tabs(ui);
        if self.history.open {
            self.scm_error(ui);
            return self.history_panel(ui);
        }
        if let Some(o) = status.ongoing {
            self.scm_ongoing(ui, o, status.count(Area::Conflict) == 0);
        }
        self.scm_message(ui, &status);
        self.scm_error(ui);
        self.scm_files(ui, &status);
    }

    fn scm_no_repo(&mut self, ui: &mut Ui) {
        if !self.scm.known {
            ui.weak(self.t(T::OutlineWorking));
            return;
        }
        ui.vertical_centered(|ui| {
            ui.weak(self.t(T::GitNoRepo));
            if self.tree.root.is_none() {
                if ui.button(self.t(T::OpenFolder)).clicked() {
                    self.queue.push(Cmd::OpenFolder);
                }
            } else if ui.button(self.t(T::GitInit)).clicked() {
                self.git_act(Act::Init);
            }
        });
    }

    /// Dal adı ve öteki işlemlerin menüsü.
    fn scm_branch(&mut self, ui: &mut Ui, s: &Status) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        let free = self.scm.busy.is_none();
        ui.horizontal(|ui| {
            let head = self.scm.head.clone().unwrap_or_default();
            let text = match &s.branch {
                Some(b) => b.clone(),
                None => fill(t(T::GitDetached), &[&head]),
            };
            let w = (ui.available_width() - 58.0).max(40.0);
            let b = Button::new(RichText::new(text).strong()).truncate();
            let r = ui.add_enabled_ui(free, |ui| ui.add_sized(vec2(w, 24.0), b)).inner;
            if r.on_hover_text(t(T::GitBranch)).clicked() {
                self.queue.push(Cmd::GitBranch);
            }
            ui.add_enabled_ui(free, |ui| {
                if icon_button(ui, Icon::Refresh, t(T::GitFetch)).clicked() {
                    self.queue.push(Cmd::GitFetch);
                }
            });
            let more = icon_button(ui, Icon::More, t(T::More));
            Popup::menu(&more).style(theme::menu_style).show(|ui| {
                ui.set_min_width(230.0);
                let item = |ui: &mut Ui, on: bool, name, tip: Option<T>| {
                    let mut r = ui.add_enabled(on && free, Button::new(t(name)));
                    if let Some(tip) = tip {
                        r = r.on_hover_text(t(tip));
                    }
                    r.clicked()
                };
                let ready = self.can_commit();
                if item(ui, ready, T::GitCommitPush, None) {
                    self.commit(true);
                }
                if item(
                    ui,
                    self.can_undo_commit(),
                    T::GitUndoCommit,
                    Some(T::GitUndoCommitHint),
                ) {
                    self.git_act(Act::Undo);
                }
                ui.separator();
                if item(ui, true, T::GitPull, None) {
                    self.git_act(Act::Pull);
                }
                if item(ui, true, T::GitPush, None) {
                    self.git_act(Act::Push);
                }
                if item(ui, true, T::GitFetch, None) {
                    self.git_act(Act::Fetch);
                }
                ui.separator();
                let dirty = !s.entries.is_empty() && !s.initial && s.ongoing.is_none();
                if item(ui, dirty, T::GitStash, None) {
                    self.git_act(Act::Stash);
                }
                if item(ui, s.ongoing.is_none(), T::GitStashPop, None) {
                    self.git_act(Act::StashPop);
                }
            });
        });
    }

    /// Alma ve gönderme düğmeleri; işlem sürerken yerinde durumu ve durdurma düğmesi.
    fn scm_remote(&mut self, ui: &mut Ui, s: &Status) {
        let lang = self.lang;
        let t = |k| lang.t(k);
        if let Some(b) = &self.scm.busy {
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.spinner();
                ui.label(t(b.label));
                if let Some(c) = &b.cancel {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t(T::Stop)).clicked() {
                            c.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    });
                }
            });
            return;
        }
        let count = |name, arrow: &str, n: usize| match n {
            0 => t(name).to_owned(),
            n => format!("{}  {arrow}{}", t(name), number(n)),
        };
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 4.0) / 2.0;
            let button = |ui: &mut Ui, on: bool, text: String, w: f32, tip| {
                let r = ui.add_enabled_ui(on, |ui| ui.add_sized(vec2(w, 24.0), Button::new(text)));
                r.inner.on_hover_text(t(tip)).clicked()
            };
            if s.upstream.is_none() {
                let on = s.branch.is_some() && !s.initial;
                if button(ui, on, t(T::GitPublish).to_owned(), w * 2.0 + 4.0, T::GitPush) {
                    self.git_act(Act::Push);
                }
                return;
            }
            let idle = s.ongoing.is_none();
            if button(ui, idle, count(T::GitPullShort, "↓", s.behind), w, T::GitPull) {
                self.git_act(Act::Pull);
            }
            if button(ui, idle, count(T::GitPushShort, "↑", s.ahead), w, T::GitPush) {
                self.git_act(Act::Push);
            }
        });
    }

    fn scm_ongoing(&mut self, ui: &mut Ui, o: Ongoing, solved: bool) {
        let name = match o {
            Ongoing::Merge => T::GitMerging,
            Ongoing::Rebase => T::GitRebasing,
            Ongoing::CherryPick => T::GitPicking,
            Ongoing::Revert => T::GitReverting,
        };
        let free = self.scm.busy.is_none();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(theme::of(ui).warn, self.t(name));
            // Birleştirme commit ile biter.
            let go = o != Ongoing::Merge;
            if go
                && ui
                    .add_enabled(free && solved, Button::new(self.t(T::GitContinue)))
                    .clicked()
            {
                self.git_act(Act::Continue(o));
            }
            if ui.add_enabled(free, Button::new(self.t(T::GitAbort))).clicked() {
                self.prompts.push_back(Prompt::GitAbort { ongoing: o });
            }
        });
    }

    fn scm_message(&mut self, ui: &mut Ui, s: &Status) {
        if s.ongoing.is_some_and(|o| o != Ongoing::Merge) {
            return;
        }
        let hint = self.t(T::GitMessage);
        let id = message_id();
        let focus = std::mem::take(&mut self.scm.focus);
        // Satır sonu eklenmeden önce alınır.
        let enter =
            ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        if let Some(draft) = self.scm.draft() {
            let r = ui.add(
                TextEdit::multiline(draft)
                    .id(id)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, hint));
            if focus {
                r.request_focus();
            }
        }
        let on = self.can_commit();
        let all = s.count(Area::Staged) == 0 && s.ongoing.is_none();
        let name = self.t(if all { T::GitCommitAll } else { T::GitCommit });
        let r = ui.add_enabled_ui(on, |ui| {
            ui.vertical_centered_justified(|ui| primary_button(ui, name))
                .inner
        });
        if (r.inner.clicked() || enter) && on {
            self.commit(false);
        }
        let root = self.scm.root.clone().unwrap_or_default();
        let docs = self.ws.docs.values().filter(|d| d.is_dirty());
        let docs: Vec<_> = docs
            .filter(|d| d.path.as_ref().is_some_and(|p| p.starts_with(&root)))
            .map(|d| d.id)
            .collect();
        if !docs.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let text = fill(self.t(T::GitUnsaved), &[&number(docs.len())]);
                ui.colored_label(theme::of(ui).warn, text);
                if ui.button(self.t(T::Save)).clicked() {
                    self.save_queue.extend(docs);
                }
            });
        }
    }

    fn scm_error(&mut self, ui: &mut Ui) {
        let Some(e) = &self.scm.error else { return };
        let (text, raw) = (self.git_fail_text(e), matches!(e, Fail::Git(_)));
        let mut close = false;
        let p = theme::of(ui);
        Frame::new()
            .fill(p.raised)
            .corner_radius(4.0)
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = icon_button(ui, Icon::Close, self.t(T::Close)).clicked();
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ScrollArea::vertical()
                            .id_salt("git_error")
                            .max_height(140.0)
                            .show(ui, |ui| {
                                let mut text = RichText::new(text).color(p.error);
                                if raw {
                                    text = text.font(FontId::monospace(11.5));
                                }
                                ui.add(Label::new(text).wrap().selectable(true));
                            });
                    });
                });
            });
        if close {
            self.scm.error = None;
        }
    }

    fn scm_files(&mut self, ui: &mut Ui, s: &Status) {
        let mut rows = vec![];
        for area in [Area::Conflict, Area::Staged, Area::Changed] {
            let files: Vec<_> = s.entries.iter().filter(|e| e.area == area).collect();
            if !files.is_empty() {
                rows.push(Row::Head(area, files.len()));
                rows.extend(files.into_iter().map(Row::File));
            }
        }
        if rows.is_empty() {
            ui.weak(self.t(T::GitClean));
            return;
        }
        let active = self.active_path();
        let root = self.scm.root.clone().unwrap_or_default();
        let active = active.as_ref().and_then(|p| p.strip_prefix(&root).ok());
        let active = active.map(|p| p.to_string_lossy().replace('\\', "/"));
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut click = None;
        ScrollArea::vertical()
            .id_salt("git_files")
            .auto_shrink(false)
            .show_rows(ui, ROW, rows.len(), |ui, range| {
                for r in &rows[range] {
                    let c = match r {
                        Row::Head(area, n) => self.scm_head(ui, s, *area, *n),
                        Row::File(e) => self.scm_file(ui, s, e, active.as_deref() == Some(&e.path)),
                    };
                    click = c.or(click.take());
                }
            });
        match click {
            Some(Click::Open(path, compare)) => self.open_entry(&path, compare),
            Some(Click::Do(act)) => self.git_act(act),
            Some(Click::Ask(p)) => self.prompts.push_back(p),
            None => {}
        }
    }

    /// Bölüm başlığı; düğmeleri bölümün tamamına işler.
    fn scm_head(&self, ui: &mut Ui, s: &Status, area: Area, n: usize) -> Option<Click> {
        let p = theme::of(ui);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let (name, tools): (T, Vec<Tool>) = match area {
            Area::Conflict => (T::GitConflicts, vec![]),
            Area::Staged => {
                let all = Click::Do(Act::Unstage(s.paths(area)));
                (T::GitStaged, vec![(Icon::Minus, T::GitUnstageAll, all)])
            }
            Area::Changed => {
                let all = Click::Do(Act::Stage(s.paths(area)));
                let files: Vec<_> = s.entries.iter().filter(|e| e.area == area).collect();
                let drop = discard(&files, false).map(|c| (Icon::Undo, T::GitDiscardAll, c));
                let mut tools = vec![(Icon::Plus, T::GitStageAll, all)];
                tools.extend(drop);
                (T::GitChanges, tools)
            }
        };
        let text = format!("{}  {}", self.t(name), number(n));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        let (click, right) = self.scm_tools(ui, rect, r.id, tools);
        let left = rect.left() + 4.0;
        text_in(ui, pos2(left, rect.center().y), right - left, &text, 12.5, p.weak);
        click
    }

    fn scm_file(&self, ui: &mut Ui, s: &Status, e: &Entry, active: bool) -> Option<Click> {
        let p = theme::of(ui);
        let (rect, r) = row(ui, ROW, active, &e.path);
        let path = e.path.trim_end_matches('/');
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let open = |compare| Click::Open(e.path.clone(), compare);
        let paths = || e.paths().collect::<Vec<_>>();
        let gone = e.sign == 'D' || e.is_dir();
        // Son commit'te hali olan dosya karşılaştırılabilir.
        let old = !gone && self.settings.git_marks && !matches!(e.sign, 'U' | 'A' | 'R' | 'C' | '!');
        let make = || {
            let mut tools: Vec<Tool> = vec![];
            match e.area {
                Area::Conflict => tools.push((Icon::Check, T::GitResolved, Click::Do(Act::Resolve(paths())))),
                Area::Staged => {
                    tools.push((Icon::Minus, T::GitUnstage, Click::Do(Act::Unstage(paths()))));
                }
                Area::Changed => {
                    tools.push((Icon::Plus, T::GitStage, Click::Do(Act::Stage(paths()))));
                    let name = if e.sign == 'U' {
                        T::GitDelete
                    } else {
                        T::GitDiscard
                    };
                    tools.extend(discard(&[e], true).map(|c| (Icon::Undo, name, c)));
                }
            }
            if old {
                tools.push((Icon::Compare, T::CompareCommit, open(true)));
            }
            tools
        };
        let mut click = None;
        r.context_menu(|ui| {
            let mut item = |ui: &mut Ui, name, c| {
                if ui.button(self.t(name)).clicked() {
                    click = Some(c);
                    ui.close();
                }
            };
            if !gone {
                item(ui, T::GitOpenFile, open(false));
            }
            if e.area == Area::Conflict {
                // Yeniden dizmede "bizim" taraf, üzerine dizilen daldır.
                let swap = s.ongoing == Some(Ongoing::Rebase);
                for (name, theirs) in [(T::GitMine, swap), (T::GitTheirs, !swap)] {
                    let path = e.path.clone();
                    item(ui, name, Click::Do(Act::Take { path, theirs }));
                }
            }
            for (_, name, c) in make() {
                item(ui, name, c);
            }
        });
        let color = match e.sign {
            '!' | 'D' => p.error,
            'U' | 'A' => theme::current(ui).editor.diff.ticks[0],
            _ => theme::current(ui).editor.diff.ticks[2],
        };
        let y = rect.center().y;
        let sign = pos2(rect.right() - 11.0, y);
        let font = FontId::monospace(12.0);
        ui.painter()
            .text(sign, Align2::CENTER_CENTER, e.sign, font, color);
        let hovered = ui.rect_contains_pointer(rect);
        let tools = if hovered { make() } else { vec![] };
        let area = rect.with_max_x(rect.right() - 20.0);
        let (tool, right) = self.scm_tools(ui, area, r.id, tools);
        let left = rect.left() + 12.0;
        let w = text_in(ui, pos2(left, y), right - left, name, 13.0, p.text);
        text_in(
            ui,
            pos2(left + w + 6.0, y),
            right - left - w - 6.0,
            dir,
            11.5,
            p.weak,
        );
        let r = r.on_hover_text(match &e.from {
            Some(f) => format!("{f} → {path}"),
            None => path.to_owned(),
        });
        if tool.is_none() && r.clicked() && !gone {
            return Some(open(false));
        }
        tool.or(click)
    }

    /// Sağa yaslı düğmeler; tıklananı ve metne kalan yerin sonunu verir.
    fn scm_tools(&self, ui: &Ui, rect: Rect, id: Id, tools: Vec<Tool>) -> (Option<Click>, f32) {
        let (mut click, mut right) = (None, rect.right());
        for (icon, name, c) in tools {
            let b = Rect::from_min_size(pos2(right - 20.0, rect.top() + 1.0), vec2(20.0, 20.0));
            let r = ui.interact(b, id.with(name as u32), Sense::click());
            icon_at(ui, b, &r, icon, self.t(name));
            if r.on_hover_text(self.t(name)).clicked() {
                click = Some(c);
            }
            right -= 21.0;
        }
        (click, right - 2.0)
    }
}
