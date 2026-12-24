//! Komutların çalıştırılması.
use crate::app::{App, memory_eol, parent_dir};
use crate::commands::Cmd;
use crate::documents::{DiskAlert, DocId, DocKey, Document, Goto, IfMissing};
use crate::files::DialogRequest;
use crate::i18n::{Lang, T, fill};
use crate::jobs::Msg;
use crate::macros::Step;
use crate::pick::{Item, Pick, PickAction, PickKind};
use crate::prompts::Prompt;
use crate::run::{self, Refused};
use crate::scm::Act;
use crate::settings::{SidebarView, ThemePref};
use crate::shell::Session;
use crate::terminal::{self, StartIn, Terminal};
use crate::theme;
use crate::ui::preview::Mode;
use crate::ui::settings_page::Page;
use eframe::Frame;
use egui::{Context, ViewportCommand};
use rp_editor::Command;
use rp_ops::{Change, Op, OpContext, OpError, Syntax};
use rp_syntax::Language;
use rp_text::{EditError, Encoding, Eol, Selection, Snapshot};
use std::path::PathBuf;

/// Bundan büyük kapsamdaki dönüşümler arka planda yapılır.
const INLINE_OP: usize = 1024 * 1024;

impl App {
    pub fn run(&mut self, cmd: Cmd, ctx: &Context, frame: &Frame) {
        self.backup.touch();
        if self.run_in_response(cmd, ctx) {
            return;
        }
        if self.preview_mode() == Mode::Preview {
            if self.run_in_preview(cmd) {
                return;
            }
            match cmd {
                // Önizlemede seçilen yazıyı egui kopyalar.
                Cmd::Edit(Command::Copy | Command::SelectAll) => return,
                // Görünmeyen metin sessizce değişmesin.
                Cmd::Edit(_)
                | Cmd::Paste
                | Cmd::Op(_)
                | Cmd::ReadJwt
                | Cmd::FilterLines
                | Cmd::Complete
                | Cmd::Snippets
                | Cmd::Find
                | Cmd::Replace
                | Cmd::FindNext
                | Cmd::FindPrev
                | Cmd::GoToLine => self.set_preview(Mode::Edit),
                _ => {}
            }
        }
        self.macros.record_cmd(cmd);
        match cmd {
            Cmd::MacroRecord => self.toggle_recording(),
            Cmd::MacroPlay => self.play_macro(Some(1)),
            Cmd::MacroRepeat => {
                self.pick = Some(Pick::macro_times(self.lang));
            }
            Cmd::Preview | Cmd::PreviewSide => {
                let to = if cmd == Cmd::Preview {
                    Mode::Preview
                } else {
                    Mode::Both
                };
                let on = self.preview_mode() == to;
                self.set_preview(if on { Mode::Edit } else { to });
            }
            Cmd::New => {
                self.ws.new_untitled();
                self.show_active();
            }
            Cmd::Open => {
                let dir = self.active_dir().or_else(|| self.tree.root.clone());
                self.dialog(DialogRequest::Open { dir }, frame);
            }
            Cmd::OpenFolder => {
                let dir = self.tree.root.clone().or_else(|| self.active_dir());
                self.dialog(DialogRequest::Folder { dir }, frame);
            }
            Cmd::Recent => self.open_pick(PickKind::Recent),
            Cmd::GoToFile => self.open_files(),
            Cmd::GoToSymbol => self.open_symbols(),
            Cmd::ShowChange => self.show_change(),
            Cmd::RevertChange => self.revert_change(),
            Cmd::CompareCommit => self.compare_with_commit(),
            Cmd::ReopenClosed => self.reopen_closed(),
            Cmd::Save => {
                if let Some(id) = self.ws.active_id() {
                    self.save_doc(id, frame);
                }
            }
            Cmd::SaveAs => {
                if let Some(id) = self.ws.active_id() {
                    self.save_as(id, frame);
                }
            }
            Cmd::SaveAll => {
                let dirty = self.ws.docs.values().filter(|d| d.is_dirty());
                self.save_queue = dirty.map(|d| d.id).collect();
            }
            Cmd::Revert => self.revert(None),
            Cmd::CloseTab => {
                let pane = self.ws.focused;
                self.request_close(pane, self.ws.panes[pane].active);
            }
            Cmd::CloseOthers => {
                if let Some(id) = self.ws.active_id() {
                    self.close_queue = self.ws.docs.keys().copied().filter(|d| *d != id).collect();
                }
            }
            Cmd::CloseAll => self.close_queue = self.ws.docs.keys().copied().collect(),
            Cmd::CopyPath => {
                if let Some(p) = self.active_path() {
                    ctx.copy_text(p.to_string_lossy().into_owned());
                }
            }
            Cmd::Reveal => {
                if let Some(p) = self.active_path()
                    && let Err(e) = crate::platform::reveal(&p)
                {
                    self.toasts.error(e.to_string());
                }
            }
            Cmd::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
            Cmd::Edit(c) => self.editor_command(c, ctx),
            Cmd::Paste => self.paste(),
            Cmd::Op(op) => self.run_op(op, None),
            Cmd::ReadJwt => self.read_jwt(),
            Cmd::Follow => self.toggle_follow(),
            Cmd::Complete => self.open_completion(),
            Cmd::Snippets => self.open_snippets(),
            Cmd::EditSnippets => self.edit_snippets(),
            Cmd::FilterLines => self.toggle_filter(),
            Cmd::Find | Cmd::Replace => self.open_find(cmd == Cmd::Replace),
            Cmd::FindNext | Cmd::FindPrev => {
                if self.find.query.pattern.is_empty() {
                    self.open_find(false);
                }
                self.jump(cmd == Cmd::FindNext);
            }
            Cmd::MarkAll => {
                if self.find.query.pattern.is_empty()
                    && let Some(s) = self.selected_line_text()
                {
                    self.set_pattern(&s);
                }
                self.find.mark_all ^= true;
            }
            Cmd::FindInFolder | Cmd::ReplaceInFolder => self.open_folder_search(cmd == Cmd::ReplaceInFolder),
            Cmd::NextResult | Cmd::PrevResult => self.step_hit(cmd == Cmd::NextResult),
            Cmd::GoToLine => self.goto_input = Some(String::new()),
            Cmd::Rename => self.open_rename(),
            Cmd::Palette => self.open_pick(PickKind::Commands),
            Cmd::QuickAccess => self.toggle_sidebar(SidebarView::Quick),
            Cmd::OpenTabs => self.toggle_sidebar(SidebarView::Tabs),
            Cmd::Outline => self.toggle_sidebar(SidebarView::Outline),
            Cmd::GitPanel => {
                self.toggle_sidebar(SidebarView::Git);
                self.scm.focus = self.scm_visible();
            }
            Cmd::GitPull => self.git_act(Act::Pull),
            Cmd::GitPush => self.git_act(Act::Push),
            Cmd::GitFetch => self.git_act(Act::Fetch),
            Cmd::GitBranch => self.open_branches(),
            Cmd::GitHistory => self.open_history(false),
            Cmd::FileHistory => self.open_history(true),
            Cmd::LineCommit => self.show_line_commit(),
            Cmd::Blame => self.settings.git_blame ^= true,
            Cmd::AddQuick => {
                if let Some(p) = self.active_path() {
                    self.add_quick(&[p], None);
                }
            }
            Cmd::Encrypt | Cmd::Decrypt => {
                if let Some(p) = self.active_path() {
                    self.toggle_seal(p);
                }
            }
            Cmd::Sidebar => {
                self.toggle_sidebar(SidebarView::Folder);
                if self.settings.sidebar
                    && self.tree.root.is_none()
                    && let Some(d) = self.active_dir()
                {
                    self.set_folder(d);
                }
            }
            Cmd::WordWrap => self.settings.word_wrap ^= true,
            Cmd::Whitespace => self.settings.show_whitespace ^= true,
            Cmd::IndentGuides => self.settings.indent_guides ^= true,
            Cmd::LineNumbers => self.settings.line_numbers ^= true,
            Cmd::Minimap => self.settings.minimap ^= true,
            Cmd::Toolbar => self.settings.toolbar ^= true,
            Cmd::ZoomIn => self.zoom(1),
            Cmd::ZoomOut => self.zoom(-1),
            Cmd::ZoomReset => self.settings.zoom = 0,
            Cmd::Split => {
                self.ws.toggle_split();
                self.show_active();
            }
            Cmd::MoveToOtherView => {
                let pane = self.ws.focused;
                self.ws.move_to_other(pane, self.ws.panes[pane].active);
                self.show_active();
            }
            Cmd::FocusOtherView => {
                self.ws.focused = (self.ws.focused + 1) % self.ws.panes.len();
                self.show_active();
            }
            Cmd::NextTab | Cmd::PrevTab => {
                self.ws.cycle(cmd == Cmd::NextTab);
                self.show_active();
            }
            Cmd::FullScreen => {
                let on = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!on));
            }
            Cmd::Run if self.is_http() => self.run_http(false),
            Cmd::Run => self.run_file(frame),
            Cmd::NewHttp => self.new_http(),
            Cmd::HttpRunAll => self.run_http(true),
            Cmd::Terminal => self.toggle_terminal(),
            Cmd::NewTerminal => {
                let dir = self.terminal_dir();
                self.start_terminal(self.settings.terminal, &dir);
            }
            Cmd::TerminalWindow => {
                let dir = self.terminal_dir();
                self.terminal_window(self.settings.terminal, &dir);
            }
            Cmd::PickTerminal => self.open_terminal_pick(),
            Cmd::RunCommands => self.open_settings(Page::Run),
            Cmd::Compare => self.toggle_compare(frame),
            Cmd::NextDiff | Cmd::PrevDiff if self.is_comparing() => self.go_to_diff(cmd == Cmd::NextDiff),
            Cmd::NextDiff | Cmd::PrevDiff => self.go_to_change(cmd == Cmd::NextDiff),
            Cmd::CopyDiff { right, all } => self.copy_diff(right, all),
            Cmd::PickLanguage => self.open_pick(PickKind::Language),
            Cmd::ReopenEncoding => {
                if self.ws.active_doc().is_some_and(|d| d.stamp.is_some()) {
                    self.open_pick(PickKind::Reopen);
                } else {
                    self.toasts.info(self.t(T::NotOnDisk));
                }
            }
            Cmd::ConvertEncoding => self.open_pick(PickKind::Convert),
            Cmd::Eol(e) => self.convert_eol(e),
            Cmd::Theme => self.open_theme_pick(),
            Cmd::Settings => self.open_settings(self.settings_ui.page),
            Cmd::About => self.about_open = true,
            Cmd::Updates => self.open_updates(),
        }
    }

    /// Değişiklik varsa önce kaydeder; hiç kaydedilmemiş belge geçici dosyadan çalışır.
    fn run_file(&mut self, frame: &Frame) {
        let Some(d) = self.ws.active_doc().filter(|d| !d.loading) else {
            return;
        };
        if d.secret.is_some() {
            // Yorumlayıcı diskteki şifreli dosyayı okurdu.
            self.toasts.error(self.t(T::RunSealed));
            return;
        }
        let (id, language) = (d.id, d.hl.language().name);
        let own = run::rule(&self.settings.run, d.path.as_deref(), language).map(|r| r.0);
        let Some(ext) = own.or_else(|| run::extension(language)) else {
            let plain = language == rp_syntax::PLAIN_TEXT.name;
            let name = if plain { self.t(T::PlainText) } else { language };
            self.toasts.error(fill(self.t(T::RunLanguage), &[name]));
            return;
        };
        let Some(path) = d.path.clone() else {
            let s = d.buffer.snapshot();
            let text = s.read(0..s.len());
            match run::write_temp(&self.data_dir.join("run"), &self.doc_name(d), ext, &text) {
                Ok(path) => self.launch(language, &path),
                Err(e) => self.toasts.error(e.to_string()),
            }
            return;
        };
        if d.is_dirty() || d.saving.is_some() {
            self.save_doc(id, frame);
            // Kayıt başlamadıysa kullanıcıya soru sorulmuştur; çalıştırma ona bağlanmaz.
            let saving = self.ws.docs.get(&id).is_some_and(|d| d.saving.is_some());
            self.run_after_save = saving.then_some(id);
        } else {
            self.launch(language, &path);
        }
    }

    /// Dosya kaydedildi; bunu bekleyen çalıştırma varsa yapılır.
    pub fn run_saved(&mut self, id: DocId) {
        if self.run_after_save != Some(id) {
            return;
        }
        self.run_after_save = None;
        let doc = self.ws.docs.get(&id);
        if let Some((language, path)) = doc.and_then(|d| Some((d.hl.language().name, d.path.clone()?))) {
            self.launch(language, &path);
        }
    }

    fn launch(&mut self, language: &str, file: &std::path::Path) {
        let path = crate::platform::search_path();
        let temp = self.data_dir.join("run");
        let custom = run::rule(&self.settings.run, Some(file), language).map(|r| run::custom(r.1, file));
        let result = match custom.map_or_else(|| run::plan(language, file, &temp, &path), Ok) {
            Ok(p) => std::fs::create_dir_all(&temp)
                .and_then(|()| {
                    if self.settings.run_inside && self.run_in_panel(&p)? {
                        return Ok(());
                    }
                    (self.launcher)(&p, self.lang.t(T::RunDone), self.lang.t(T::RunClose))
                })
                .map_err(|e| e.to_string()),
            Err(Refused::Missing(names)) => Err(fill(self.t(T::RunMissing), &[language, &names])),
            Err(Refused::Language) => Err(fill(self.t(T::RunLanguage), &[language])),
        };
        if let Err(text) = result {
            self.toasts.error(text);
        }
    }

    /// Ayara göre etkin dosyanın veya açık klasörün yolu.
    fn terminal_dir(&self) -> PathBuf {
        let (file, folder) = (self.active_dir(), self.tree.root.clone());
        let dir = match self.settings.terminal_start {
            StartIn::File => file.or(folder),
            StartIn::Folder => folder.or(file),
        };
        dir.unwrap_or_else(crate::platform::home)
    }

    /// Paneli açar; açıksa odaklar, zaten odaktaysa gizler.
    fn toggle_terminal(&mut self) {
        let t = &mut self.terminals;
        if t.open && t.focused {
            self.hide_terminals();
        } else if t.list.is_empty() {
            let dir = self.terminal_dir();
            self.start_terminal(self.settings.terminal, &dir);
        } else {
            t.open = true;
            t.focus = true;
            self.focus_editor = false;
        }
    }

    /// Ayara göre uygulama içinde veya ayrı pencerede yeni terminal açar.
    pub fn start_terminal(&mut self, kind: Terminal, dir: &std::path::Path) {
        let command = &self.settings.terminal_command;
        let path = crate::platform::search_path();
        let empty = kind == Terminal::Custom && command.trim().is_empty();
        let inside = self.settings.terminal_inside && !empty;
        let plan = inside.then(|| terminal::plan_inside(kind, command, dir, &path));
        let result = match plan.flatten() {
            None => return self.terminal_window(kind, dir),
            Some(Ok((p, name))) => Session::start(self.jobs.context(), &p, vec![], name, self.terminals.size)
                .map_err(|e| format!("{}: {e}", dir.display())),
            Some(Err(name)) => Err(fill(self.t(T::TerminalMissing), &[&name])),
        };
        match result {
            Ok(s) => {
                let t = &mut self.terminals;
                t.list.push(s);
                t.active = t.list.len() - 1;
                t.open = true;
                t.focus = true;
                self.focus_editor = false;
            }
            Err(text) => self.toasts.error(text),
        }
    }

    fn terminal_window(&mut self, kind: Terminal, dir: &std::path::Path) {
        let command = &self.settings.terminal_command;
        if kind == Terminal::Custom && command.trim().is_empty() {
            self.toasts.error(self.t(T::TerminalEmpty));
            return;
        }
        let path = crate::platform::search_path();
        let result = match terminal::plan(kind, command, dir, &path) {
            Ok(p) => (self.open_terminal)(&p).map_err(|e| format!("{}: {e}", dir.display())),
            Err(name) => Err(fill(self.t(T::TerminalMissing), &[&name])),
        };
        if let Err(text) = result {
            self.toasts.error(text);
        }
    }

    fn open_terminal_pick(&mut self) {
        let path = crate::platform::search_path();
        let mut all = terminal::installed(&path);
        if !self.settings.terminal_command.trim().is_empty() {
            all.push((Terminal::Custom, self.t(T::TerminalCustom)));
        }
        let dir = self.terminal_dir();
        let item = |(kind, name): (Terminal, &str)| {
            let detail = match kind {
                Terminal::Custom => self.settings.terminal_command.trim().to_owned(),
                _ => String::new(),
            };
            let mut i = Item::new(name.to_owned(), PickAction::Terminal(kind, dir.clone())).detail(detail);
            i.current = kind == self.settings.terminal;
            i
        };
        let items = all.into_iter().map(item).collect();
        self.pick = Some(Pick::from_items(PickKind::Terminal, items));
    }

    /// Dosyayı terminal panelinde çalıştırır; panelde çalışamayacaksa `false`. Aynı dosyanın ya da
    /// biten bir çalıştırmanın sekmesi yeniden kullanılır.
    pub fn run_in_panel(&mut self, p: &run::Plan) -> std::io::Result<bool> {
        let t = |k| self.lang.t(k);
        let Some((plan, env)) = run::inside(p, t(T::RunDone), t(T::RunClose)) else {
            return Ok(false);
        };
        let list = &self.terminals.list;
        let same = list.iter().position(|s| s.file.as_deref() == Some(p.file()));
        let spare = || list.iter().position(|s| s.file.is_some() && s.finished());
        let at = same.or_else(spare);
        // Çalışan program durmadan yenisi başlarsa derlenen dosyanın üzerine yazılamaz.
        if let Some(i) = at.filter(|&i| !list[i].finished()) {
            let old = self.terminals.list.remove(i);
            self.terminals.active = self
                .terminals
                .active
                .min(self.terminals.list.len().saturating_sub(1));
            self.terminals.restart = old.stop().map(|w| (w, p.clone(), i));
            return Ok(true);
        }
        let name = p.file().file_name().unwrap_or_default().to_string_lossy();
        let name = format!("▶ {name}");
        let mut s = Session::start(self.jobs.context(), &plan, env, name, self.terminals.size)?;
        s.file = Some(p.file().to_path_buf());
        let t = &mut self.terminals;
        match at {
            Some(i) => {
                t.list[i] = s;
                t.active = i;
            }
            None => {
                t.list.push(s);
                t.active = t.list.len() - 1;
            }
        }
        // Odak neredeyse orada kalır; editörde yazmaya devam edilebilir.
        t.open = true;
        Ok(true)
    }

    /// Durması beklenen programın yerine yenisini başlatır.
    pub fn restart_run(&mut self, ctx: &Context) {
        let Some((worker, plan, at)) = self.terminals.restart.take() else {
            return;
        };
        if !worker.is_finished() {
            self.terminals.restart = Some((worker, plan, at));
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
            return;
        }
        if let Err(e) = self.run_in_panel(&plan) {
            self.toasts.error(e.to_string());
            return;
        }
        let t = &mut self.terminals;
        if t.active + 1 == t.list.len() && at < t.active {
            let s = t.list.remove(t.active);
            t.list.insert(at, s);
            t.active = at;
        }
    }

    /// Kenar panelinde görünümü açar; zaten görünüyorsa paneli kapatır.
    fn toggle_sidebar(&mut self, view: SidebarView) {
        let s = &mut self.settings;
        s.sidebar = !(s.sidebar && s.sidebar_view == view);
        s.sidebar_view = view;
    }

    /// Menüde onay işareti gösterilecek komutlar.
    pub fn checked(&self, cmd: Cmd) -> bool {
        let s = &self.settings;
        match cmd {
            Cmd::Sidebar => s.sidebar && s.sidebar_view == SidebarView::Folder,
            Cmd::QuickAccess => s.sidebar && s.sidebar_view == SidebarView::Quick,
            Cmd::OpenTabs => s.sidebar && s.sidebar_view == SidebarView::Tabs,
            Cmd::Outline => s.sidebar && s.sidebar_view == SidebarView::Outline,
            Cmd::GitPanel => self.scm_visible(),
            Cmd::Blame => s.git_blame,
            Cmd::FindInFolder => s.sidebar && s.sidebar_view == SidebarView::Search,
            Cmd::WordWrap => s.word_wrap,
            Cmd::Whitespace => s.show_whitespace,
            Cmd::IndentGuides => s.indent_guides,
            Cmd::Preview => self.preview_mode() == Mode::Preview,
            Cmd::PreviewSide => self.preview_mode() == Mode::Both,
            Cmd::LineNumbers => s.line_numbers,
            Cmd::Minimap => s.minimap,
            Cmd::Toolbar => s.toolbar,
            Cmd::Split => self.ws.panes.len() > 1,
            Cmd::MarkAll => self.find.mark_all,
            Cmd::Compare => self.is_comparing(),
            Cmd::MacroRecord => self.macros.recording.is_some(),
            Cmd::Follow => self.ws.active_doc().is_some_and(|d| d.follow),
            Cmd::FilterLines => self.ws.active_tab().is_some_and(|t| t.filter.is_some()),
            Cmd::Eol(e) => self.ws.active_doc().is_some_and(|d| d.format.eol == e),
            _ => false,
        }
    }

    pub fn enabled(&self, cmd: Cmd) -> bool {
        if matches!(cmd, Cmd::GitPull | Cmd::GitPush | Cmd::GitFetch | Cmd::GitBranch) {
            return self.scm.root.is_some() && self.scm.busy.is_none();
        }
        if cmd == Cmd::GitHistory {
            return self.scm.root.is_some();
        }
        let Some(d) = self.ws.active_doc() else {
            return true;
        };
        match cmd {
            Cmd::Edit(Command::Undo) => d.buffer.can_undo() && !self.is_read_only(),
            Cmd::Edit(Command::Redo) => d.buffer.can_redo() && !self.is_read_only(),
            Cmd::Run => !d.loading,
            Cmd::HttpRunAll => self.is_http() && !d.loading,
            Cmd::Paste
            | Cmd::Op(_)
            | Cmd::Eol(_)
            | Cmd::ConvertEncoding
            | Cmd::Complete
            | Cmd::Snippets
            | Cmd::Edit(Command::Cut | Command::Indent | Command::Outdent) => !self.is_read_only(),
            Cmd::MacroRecord => self.macros.playing.is_none(),
            Cmd::MacroPlay | Cmd::MacroRepeat => {
                let m = &self.macros;
                !m.last.is_empty() && m.recording.is_none() && m.playing.is_none() && !self.is_read_only()
            }
            Cmd::Follow => d.follow || self.can_follow(d),
            Cmd::FilterLines => !self.is_comparing(),
            Cmd::CopyPath | Cmd::AddQuick => d.path.is_some(),
            Cmd::Rename => self.can_rename(d.id),
            Cmd::Preview | Cmd::PreviewSide => self.has_preview(d.id),
            Cmd::Encrypt => d.stamp.is_some() && d.secret.is_none() && !d.loading,
            Cmd::Decrypt => d.stamp.is_some() && d.secret.is_some() && !d.loading,
            Cmd::Reveal | Cmd::Revert | Cmd::ReopenEncoding => d.stamp.is_some(),
            Cmd::NextDiff | Cmd::PrevDiff => self.is_comparing() || self.has_git_marks(),
            Cmd::CopyDiff { .. } => self.is_comparing(),
            Cmd::FocusOtherView => self.ws.panes.len() > 1,
            Cmd::MoveToOtherView => self.ws.panes.len() > 1 || self.ws.panes[0].tabs.len() > 1,
            Cmd::ReopenClosed => !self.closed.is_empty(),
            Cmd::NextResult | Cmd::PrevResult => self.folder.total > 0,
            Cmd::ShowChange | Cmd::RevertChange => self.has_git_marks(),
            Cmd::CompareCommit | Cmd::FileHistory => self.has_commit_text(),
            Cmd::LineCommit => self.has_commit_text() && self.settings.git_blame,
            Cmd::Recent => !self.state.recent.is_empty(),
            _ => true,
        }
    }

    pub fn active_path(&self) -> Option<PathBuf> {
        self.ws.active_doc()?.path.clone()
    }
    fn active_dir(&self) -> Option<PathBuf> {
        parent_dir(self.active_path().as_deref())
    }

    /// Etkin sekmeyi görünür yapar ve klavyeyi editöre verir.
    pub fn show_active(&mut self) {
        self.scroll_to_tab = true;
        self.focus_editor = true;
        self.find.cancel_jump();
    }

    pub fn zoom(&mut self, delta: i32) {
        self.settings.zoom += delta;
        self.settings.sanitize();
    }

    pub fn dialog(&mut self, req: DialogRequest, frame: &Frame) {
        if !self.dialog_open {
            self.dialog_open = true;
            self.dialogs.show(req, &self.jobs, frame);
        }
    }

    pub fn open_pick(&mut self, kind: PickKind) {
        self.pick = Some(Pick::new(
            kind,
            self.lang,
            self.ws.active_doc(),
            &self.state.recent,
        ));
    }

    /// Ayarlarda ve listede gösterilen temalar ve adları.
    pub fn theme_names(&self) -> Vec<(ThemePref, String)> {
        let own = [
            (ThemePref::System, T::FollowSystem),
            (ThemePref::Dark, T::ThemeDark),
            (ThemePref::Light, T::ThemeLight),
        ];
        let named = theme::all().iter().filter(|t| !t.name.is_empty());
        own.map(|(p, t)| (p, self.t(t).to_owned()))
            .into_iter()
            .chain(named.map(|t| (t.pref, t.name.to_owned())))
            .collect()
    }

    fn open_theme_pick(&mut self) {
        let items = self.theme_names().into_iter().map(|(pref, name)| {
            let theme = theme::all().iter().find(|t| t.pref == pref);
            let kind = theme.filter(|t| !t.name.is_empty()).map(|t| {
                let kind = if t.dark { T::ThemeDark } else { T::ThemeLight };
                self.t(kind).to_owned()
            });
            let mut item = Item::new(name, PickAction::Theme(pref)).detail(kind.unwrap_or_default());
            item.current = pref == self.settings.theme;
            item
        });
        self.pick = Some(Pick::from_items(PickKind::Theme, items.collect()));
    }

    pub fn run_pick(&mut self, a: PickAction) {
        self.focus_editor = true;
        match a {
            PickAction::Run(c) if self.enabled(c) => self.queue.push(c),
            PickAction::Run(_) => {}
            PickAction::Language(l) => {
                if let Some((_, d)) = self.ws.active_mut() {
                    d.set_language(l);
                }
            }
            PickAction::Reopen(e) => self.revert(Some(e)),
            PickAction::Convert(e, bom) => {
                if let Some((_, d)) = self.ws.active_mut()
                    && !d.read_only()
                {
                    d.format.encoding = e;
                    d.format.bom = bom;
                }
            }
            PickAction::Eol(e) => self.convert_eol(e),
            PickAction::Macro(n) => self.play_macro(n),
            PickAction::Theme(t) => self.settings.theme = t,
            PickAction::Compare(other) => {
                if let Some(id) = self.ws.active_id() {
                    self.start_compare(id, other);
                }
            }
            PickAction::Terminal(kind, dir) => {
                self.focus_editor = true;
                self.start_terminal(kind, &dir);
            }
            PickAction::CompareFile => {
                let dir = self.active_dir();
                let doc = self.ws.active_id();
                self.dialog_request = doc.map(|doc| DialogRequest::Compare { doc, dir });
            }
            PickAction::Snippet(text) => self.insert_snippet(&text),
            PickAction::Git(act) => self.git_act(act),
            PickAction::OpenAt(p, at) => self.open_path(p, at),
            PickAction::Symbol(range, line) => self.go_to_symbol(range, line),
            PickAction::Open(p) => self.open_with(p, None, IfMissing::Forget),
        }
    }

    /// Diskten yeniden okur; kaydedilmemiş değişiklik varsa önce sorar.
    fn revert(&mut self, encoding: Option<Encoding>) {
        let Some(d) = self.ws.active_doc() else { return };
        if d.loading || d.saving.is_some() || d.stamp.is_none() {
            return;
        }
        let id = d.id;
        if d.is_dirty() {
            self.prompts.push_back(Prompt::Reload { doc: id, encoding });
        } else {
            self.reload(id, encoding);
        }
    }

    pub fn editor_command(&mut self, c: Command, ctx: &Context) {
        let pane = self.ws.focused;
        let options = self.ws.active_doc().map(|d| self.editor_options(d));
        let places = matches!(c, Command::Undo | Command::Redo)
            .then(|| self.places())
            .flatten();
        let (Some(mut options), Some((tab, doc))) = (options, self.ws.active_mut()) else {
            return;
        };
        if doc.loading {
            return;
        }
        options.read_only |= tab.filter.is_some();
        let (key, ready) = (doc.key(), doc.buffer.snapshot().index_ready());
        let changed = tab.view.exec(ctx, c, &mut doc.buffer, &mut doc.hl, &options);
        let deferred = tab.view.take_deferred();
        let edits_text = matches!(c, Command::Cut | Command::Indent | Command::Outdent);
        if !changed && edits_text && !ready {
            self.edit_error(&EditError::NotReady);
        }
        if c == Command::ClearBookmarks {
            self.relocations.forget_marks(key.id, pane);
        }
        let steps = self.after_edit(pane, key);
        if let (Some(p), [step]) = (places, steps.as_slice()) {
            let known = self.ws.docs.get(&key.id).map(|d| d.moves_from(key.revision));
            self.remap(&p, step, &known.unwrap_or_default());
        }
        self.run_deferred(deferred);
        self.focus_editor = true;
    }

    /// Büyük seçimde editörün uygulamaya bıraktığı girintileme.
    pub fn run_deferred(&mut self, c: Option<Command>) {
        match c {
            Some(Command::Indent) => self.run_op(Op::Indent, None),
            Some(Command::Outdent) => self.run_op(Op::Outdent, None),
            _ => {}
        }
    }

    fn paste(&mut self) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(t) => self.paste_text(&t),
            Err(arboard::Error::ContentNotAvailable) => {}
            Err(e) => self.toasts.error(e.to_string()),
        }
    }

    /// Satır sonları belgeninkine çevrilerek yapıştırılır.
    pub fn paste_text(&mut self, text: &str) {
        let pane = self.ws.focused;
        let Some(doc) = self.ws.active_doc() else {
            return;
        };
        if doc.loading || text.is_empty() {
            return;
        }
        if self.refuse_edit() {
            return;
        }
        let Some((tab, doc)) = self.ws.active_mut() else {
            return;
        };
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        if doc.format.eol == Eol::CrLf {
            text = text.replace('\n', "\r\n");
        }
        self.macros.record(Step::Paste(text.clone()));
        let key = doc.key();
        match tab.view.paste(&mut doc.buffer, &mut doc.hl, &text) {
            Ok(()) => {
                self.after_edit(pane, key);
            }
            Err(e) => self.edit_error(&e),
        }
        self.focus_editor = true;
    }

    pub fn convert_eol(&mut self, eol: Eol) {
        // CR bellekte LF tutulur; dönüşüm kaydederken yapılır.
        self.run_op(Op::ConvertEol(memory_eol(eol)), Some(eol));
    }

    /// Küçük kapsam hemen, büyük kapsam arka planda işlenir.
    fn run_op(&mut self, op: Op, eol: Option<Eol>) {
        if self.op_running {
            return;
        }
        let Some(doc) = self.ws.active_doc() else {
            return;
        };
        if doc.loading {
            return;
        }
        if self.refuse_edit() {
            return;
        }
        let Some((tab, doc)) = self.ws.active() else {
            return;
        };
        let s = doc.buffer.snapshot();
        if !s.index_ready() {
            self.edit_error(&EditError::NotReady);
            return;
        }
        let key = doc.key();
        let selections = tab.view.selections().to_vec();
        let ctx = self.op_context(op, doc, doc.hl.language());
        let selected = selections.iter().any(|s| !s.is_empty());
        // Bu işlemler seçim yokken yalnızca imleç satırına dokunur.
        let local = matches!(
            op,
            Op::DuplicateLines
                | Op::DeleteLines
                | Op::MoveLinesUp
                | Op::MoveLinesDown
                | Op::JoinLines
                | Op::ToggleLineComment
                | Op::Upper
                | Op::Lower
                | Op::TitleCase
                | Op::InvertCase
                | Op::Base64Encode
                | Op::Base64Decode
                | Op::UrlEncode
                | Op::UrlDecode
                | Op::TimeToDate
                | Op::DateToTime
                | Op::Sha256
                | Op::NewGuid
                | Op::Indent
                | Op::Outdent
        );
        let scope = if eol.is_some() || (!selected && !local) {
            s.len()
        } else {
            touched(&s, &selections)
        };
        let work = move || rp_ops::apply(op, &s, &selections, &ctx).map_err(Some);
        if scope <= INLINE_OP {
            self.on_op(key, work(), eol);
        } else {
            self.op_running = true;
            self.jobs.spawn(
                move |_| Msg::Op {
                    key,
                    result: work(),
                    eol,
                },
                move || Msg::Op {
                    key,
                    result: Err(None),
                    eol,
                },
            );
        }
    }

    pub(crate) fn op_context(&self, op: Op, doc: &Document, language: Language) -> OpContext<'static> {
        let s = &self.settings;
        let (tab_width, insert_spaces) = match op {
            Op::Format => s.format.indent.of(s),
            _ => (s.tab_width, s.insert_spaces),
        };
        OpContext {
            tab_width,
            eol: memory_eol(doc.format.eol),
            line_comment: language.line_comment,
            insert_spaces,
            syntax: Syntax::of_language(language.name),
            format: s.format.options(),
        }
    }

    pub(crate) fn op_error(&mut self, e: &OpError) {
        let text = match e {
            OpError::NoFormat => {
                let name = self.ws.active_doc().map(|d| d.hl.language().name);
                let name = name.filter(|n| *n != rp_syntax::PLAIN_TEXT.name);
                fill(self.t(T::NoFormat), &[name.unwrap_or(self.t(T::PlainText))])
            }
            e => sentence(&e.message(self.lang.is_turkish()), self.lang),
        };
        self.toasts.error(text);
    }

    pub fn on_op(&mut self, key: DocKey, result: Result<Change, Option<OpError>>, eol: Option<Eol>) {
        let change = match result {
            Ok(c) => c,
            Err(Some(e)) => return self.op_error(&e),
            Err(None) => {
                let text = fill(self.t(T::OperationFailed), &[self.t(T::InternalError)]);
                return self.toasts.error(text);
            }
        };
        if self.ws.active_doc().map(Document::key) != Some(key) {
            self.toasts.error(self.lang.t(T::DocumentChanged));
            return;
        }
        if !change.edits.is_empty() && !self.apply_edits(&change.edits, change.selections) {
            return;
        }
        if let (Some(e), Some((_, d))) = (eol, self.ws.active_mut()) {
            d.set_eol(e, key.revision);
        }
        self.focus_editor = true;
    }

    /// Tek satırlık, makul uzunluktaki seçim.
    pub fn selected_line_text(&self) -> Option<String> {
        let r = self.ws.active_tab()?.view.primary().range();
        if r.is_empty() || r.len() > 500 {
            return None;
        }
        let bytes = self.ws.active_doc()?.buffer.snapshot().read(r);
        String::from_utf8(bytes)
            .ok()
            .filter(|s| !s.contains(['\n', '\r']))
    }

    fn set_pattern(&mut self, s: &str) {
        self.find.query.pattern = if self.find.query.regex {
            escape_regex(s)
        } else {
            s.to_owned()
        };
    }

    fn open_find(&mut self, replace: bool) {
        // Çubuk açıkken eşleşme seçilidir; kullanıcının yazdığı ifadeyi ezme.
        if !self.find.open
            && let Some(s) = self.selected_line_text()
        {
            self.set_pattern(&s);
        }
        self.find.open = true;
        self.find.show_replace = replace;
        self.find.focus = true;
        self.find.not_found = false;
        self.focus_editor = false;
        let start = self.ws.active_tab().map_or(0, |t| t.view.primary().range().start);
        self.find.origin = start;
        self.find.seen = self.selected_range();
    }

    fn selected_range(&self) -> Option<(DocId, std::ops::Range<usize>)> {
        let t = self.ws.active_tab()?;
        Some((t.doc, t.view.primary().range()))
    }

    pub fn close_find(&mut self) {
        self.find.open = false;
        self.find.bounds = None;
        self.focus_editor = true;
    }

    /// Seçim içinde aramayı açar/kapatır.
    pub fn toggle_find_in_selection(&mut self) {
        let on = self
            .ws
            .active_doc()
            .is_some_and(|d| self.find.bounds_for(d.key()).is_some());
        self.find.bounds = None;
        if on {
            return;
        }
        if let Some(t) = self.ws.active_tab() {
            let r = t.view.primary().range();
            if !r.is_empty() {
                self.find.origin = r.start;
                self.find.seen = Some((t.doc, r.clone()));
                self.find.bounds = Some(r);
                self.find.bounds_doc = Some(t.doc);
            }
        }
    }

    pub fn jump(&mut self, forward: bool) {
        let Some(t) = self.ws.active_tab() else { return };
        let from = t.view.primary().range();
        self.find.origin = from.start;
        self.find.seen = self.selected_range();
        self.record_find(forward, false);
        self.jump_from(from, forward);
    }

    /// Yazarken arama: imleç taşınmadıkça hep aynı başlangıçtan ilk eşleşme.
    pub fn jump_incremental(&mut self) {
        let now = self.selected_range();
        if now != self.find.seen {
            self.find.origin = now.as_ref().map_or(0, |n| n.1.start);
            self.find.seen = now;
        }
        let o = self.find.origin;
        self.record_find(true, true);
        self.jump_from(o..o, true);
    }

    fn record_find(&mut self, forward: bool, typing: bool) {
        let query = self.find.query.clone();
        if !query.pattern.is_empty() {
            self.macros.record(Step::Find {
                query,
                forward,
                typing,
            });
        }
    }

    fn jump_from(&mut self, from: std::ops::Range<usize>, forward: bool) {
        if let Some(d) = self.ws.active_doc()
            && !d.loading
        {
            let (key, s) = (d.key(), d.buffer.snapshot());
            let from = from.start.min(s.len())..from.end.min(s.len());
            self.find.start_jump(&self.jobs, key, s, from, forward);
        }
    }

    pub fn replace_one(&mut self) {
        if let (Some(d), Some(t)) = (self.ws.active_doc(), self.ws.active_tab())
            && !d.loading
        {
            let sel = t.view.primary().range();
            self.find
                .start_replace_one(&self.jobs, d.key(), d.buffer.snapshot(), sel);
        }
    }

    pub fn replace_all(&mut self) {
        if let Some(places) = self.places()
            && let Some(d) = self.ws.active_doc()
            && !d.loading
        {
            self.find
                .start_replace_all(&self.jobs, d.key(), d.buffer.snapshot(), places.positions());
        }
    }

    /// "Satıra git" girdisi: `satır` veya `satır:sütun`.
    pub fn go_to_line(&mut self, input: &str) -> bool {
        let mut parts = input.split([':', ',']).map(|p| p.trim().parse::<usize>());
        let Some(Ok(line)) = parts.next() else {
            return false;
        };
        let col = parts.next().and_then(Result::ok).unwrap_or(1);
        if let Some((tab, _)) = self.ws.active_mut() {
            tab.goto = Some(Goto::Column(line.saturating_sub(1), col.saturating_sub(1)));
        }
        self.focus_editor = true;
        true
    }

    /// Uyarı şeridindeki "bendekini koru".
    pub fn keep_mine(&mut self, id: DocId) {
        if let Some(d) = self.ws.docs.get_mut(&id) {
            d.stamp = match d.alert.take() {
                Some(DiskAlert::Changed(s)) => Some(s),
                _ => None,
            };
            d.force_dirty();
        }
    }
}

/// Seçimlerin değdiği satırların uzunluğu. Satır taşıma ve birleştirme komşu satırları da okur.
fn touched(s: &Snapshot, selections: &[Selection]) -> usize {
    let size = |x: &Selection| {
        let first = s.line_of(x.range().start).saturating_sub(1);
        let last = s.line_of(x.range().end) + 1;
        let end = s.line_range(last).map_or(s.len(), |r| r.end);
        end - s.line_start(first).unwrap_or(0)
    };
    selections.iter().map(size).sum()
}

/// İlk harfi arayüz dilinin kuralıyla büyütür.
fn sentence(s: &str, lang: Lang) -> String {
    let mut c = s.chars();
    match c.next() {
        Some('i') if lang.is_turkish() => format!("İ{}", c.as_str()),
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

pub fn escape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
