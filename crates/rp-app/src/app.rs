//! Uygulama durumu, ileti pompası ve kare döngüsü.
use crate::cli::OpenTarget;
use crate::commands::{self, Cmd};
use crate::documents::{DiskAlert, DocId, DocKey, Document, Goto, IfMissing, Workspace};
use crate::files::{DialogRequest, Dialogs, Watcher};
use crate::folder_search::FolderSearch;
use crate::i18n::{Lang, T, fill};
use crate::jobs::{Jobs, Msg};
use crate::lifecycle::{Backup, Quit};
use crate::pick::Pick;
use crate::prompts::{Answer, Prompt};
use crate::search::{Find, SearchMsg};
use crate::session::Session;
use crate::settings::{self, MachineState, Problem, Settings, ThemePref};
use crate::sidebar::Tree;
use crate::toasts::Toasts;
use crate::{fonts, theme};
use eframe::Frame;
use egui::{Context, Event, ViewportCommand};
use rp_editor::EditorOptions;
use rp_text::{Edit, EditError, Eol, Selection};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

pub struct Config {
    pub data_dir: PathBuf,
    pub targets: Vec<OpenTarget>,
    pub dialogs: Box<dyn Dialogs>,
    pub watch_interval: Duration,
}

pub struct App {
    pub ws: Workspace,
    pub settings: Settings,
    saved_settings: Settings,
    settings_writable: bool,
    pub state: MachineState,
    state_writable: bool,
    pub lang: Lang,
    pub jobs: Jobs,
    rx: Receiver<Msg>,
    pub dialogs: Box<dyn Dialogs>,
    pub dialog_open: bool,
    pub find: Find,
    pub folder: FolderSearch,
    pub tree: Tree,
    pub pick: Option<Pick>,
    pub prompts: VecDeque<Prompt>,
    /// Açıksa "satıra git" kutusunun metni.
    pub goto_input: Option<String>,
    pub settings_open: bool,
    pub about_open: bool,
    pub toasts: Toasts,
    pub backup: Backup,
    pub quit: Quit,
    /// Sırayla kapatılacak ve kaydedilecek belgeler.
    pub close_queue: VecDeque<DocId>,
    pub save_queue: VecDeque<DocId>,
    pub closed: Vec<PathBuf>,
    watcher: Watcher,
    was_focused: bool,
    /// Arayüzde tıklanan komutlar; kare sonunda çalışır.
    pub queue: Vec<Cmd>,
    /// Arayüzden gelen, `Frame` gerektiren istekler.
    pub dialog_request: Option<DialogRequest>,
    pub answers: Vec<(Prompt, Answer)>,
    pub focus_editor: bool,
    pub op_running: bool,
    pub scroll_to_tab: bool,
    pub data_dir: PathBuf,
    /// Dil tanımları ilk kareden sonra arka planda yüklenir.
    preloaded: bool,
    title: String,
    applied_theme: Option<ThemePref>,
}

impl App {
    pub fn new(ctx: &Context, cfg: Config) -> Self {
        let (jobs, rx) = Jobs::new(ctx.clone());
        let loaded = settings::load::<Settings>(&cfg.data_dir.join("settings.toml"));
        let mut settings = loaded.value;
        settings.sanitize();
        let state = settings::load::<MachineState>(&cfg.data_dir.join("state.toml"));
        let lang = settings.language.resolve();
        fonts::install(ctx);
        theme::install(ctx);
        let (session, manifest, session_error) = match Session::open(&cfg.data_dir.join("backup")) {
            Ok((s, m)) => (Some(s), m, None),
            Err(e) => (None, Default::default(), Some(e.to_string())),
        };
        let unread = session.as_ref().map(Session::unread).unwrap_or_default();
        let mut app = Self {
            ws: Workspace::default(),
            saved_settings: settings.clone(),
            settings,
            settings_writable: loaded.writable,
            state: state.value,
            state_writable: state.writable,
            lang,
            watcher: Watcher::start(jobs.clone(), cfg.watch_interval),
            jobs,
            rx,
            dialogs: cfg.dialogs,
            dialog_open: false,
            find: Find::new(),
            folder: FolderSearch::default(),
            tree: Tree::default(),
            pick: None,
            prompts: VecDeque::new(),
            goto_input: None,
            settings_open: false,
            about_open: false,
            toasts: Toasts::default(),
            backup: Backup::new(session),
            quit: Quit::No,
            close_queue: VecDeque::new(),
            save_queue: VecDeque::new(),
            closed: vec![],
            was_focused: true,
            queue: vec![],
            dialog_request: None,
            answers: vec![],
            focus_editor: true,
            op_running: false,
            scroll_to_tab: true,
            data_dir: cfg.data_dir,
            preloaded: false,
            title: String::new(),
            applied_theme: None,
        };
        for problem in [loaded.problem, state.problem].into_iter().flatten() {
            let text = match problem {
                Problem::Corrupt(p) => fill(app.t(T::SettingsCorrupt), &[&p.to_string_lossy()]),
                Problem::Unreadable(e) => fill(app.t(T::SettingsUnreadable), &[&e]),
            };
            app.toasts.error(text);
        }
        if let Some(e) = session_error {
            app.toasts.error(fill(app.t(T::SessionFailed), &[&e]));
        }
        for p in unread {
            app.toasts
                .error(fill(app.t(T::BackupUnread), &[&p.to_string_lossy()]));
        }
        app.restore_session(manifest);
        for t in cfg.targets {
            app.open_target(t.path, target_goto(t.line, t.column));
        }
        app
    }

    pub fn t(&self, t: T) -> &'static str {
        self.lang.t(t)
    }

    pub fn editor_options(&self, doc: &Document) -> EditorOptions {
        EditorOptions {
            font: egui::FontId::monospace(self.settings.editor_font_size()),
            tab_width: self.settings.tab_width,
            insert_spaces: self.settings.insert_spaces,
            word_wrap: self.settings.word_wrap,
            show_whitespace: self.settings.show_whitespace,
            line_numbers: self.settings.line_numbers,
            minimap: self.settings.minimap,
            read_only: doc.loading,
            eol: memory_eol(doc.format.eol),
        }
    }

    /// `pane` içindeki görünümün yaptığı düzenlemeleri diğer görünüme ve aramaya yansıtır.
    pub fn after_edit(&mut self, pane: usize, before: DocKey) {
        if let Some(d) = self.ws.docs.get_mut(&before.id)
            && d.generation == before.generation
        {
            d.follow_eol(before.revision);
        }
        let tabs = self.ws.panes.get_mut(pane).map(|p| &mut p.tabs);
        let Some(tab) = tabs.and_then(|t| t.iter_mut().find(|t| t.doc == before.id)) else {
            return;
        };
        let steps = tab.view.take_edits();
        for step in &steps {
            self.ws.rebase_others(pane, before.id, step);
            self.find.on_edit(before, step);
        }
        if !steps.is_empty() {
            self.backup.touch();
        }
    }

    /// Düzenlemeleri etkin görünüm üzerinden uygular.
    pub fn apply_edits(&mut self, edits: &[Edit], after: Vec<Selection>) -> bool {
        let pane = self.ws.focused;
        let Some((tab, doc)) = self.ws.active_mut() else {
            return false;
        };
        let key = doc.key();
        let result = if doc.loading {
            Err(EditError::NotReady)
        } else {
            tab.view.apply(&mut doc.buffer, &mut doc.hl, edits, after, false)
        };
        match result {
            Ok(()) => {
                self.after_edit(pane, key);
                true
            }
            Err(e) => {
                self.edit_error(&e);
                false
            }
        }
    }

    pub fn edit_error(&mut self, e: &EditError) {
        let text = match e {
            EditError::NotReady => self.t(T::StillIndexing).to_owned(),
            EditError::InvalidEdits => fill(self.t(T::OperationFailed), &[&e.to_string()]),
        };
        self.toasts.error(text);
    }

    fn pump(&mut self, ctx: &Context, frame: &Frame) {
        while let Ok(msg) = self.rx.try_recv() {
            self.on_msg(msg, frame);
            // İletiler oturumu etkileyebilir; ucuz bir karşılaştırma planlanır.
            self.backup.touch();
            ctx.request_repaint();
        }
    }

    fn on_msg(&mut self, msg: Msg, frame: &Frame) {
        match msg {
            Msg::Loaded {
                doc,
                generation,
                result,
            } => self.on_loaded(doc, generation, result),
            Msg::Restored { doc, result } => self.on_restored(doc, result),
            Msg::Saved { doc, outcome } => self.on_saved(doc, outcome),
            Msg::Disk(changes) => {
                for (id, old, now) in changes {
                    let Some(d) = self.ws.docs.get_mut(&id) else {
                        continue;
                    };
                    // Denetim sürerken belge kaydedildiyse sonuç eskidir.
                    if d.stamp != Some(old) || d.saving.is_some() || d.loading {
                        continue;
                    }
                    d.alert = Some(now.map_or(DiskAlert::Deleted, DiskAlert::Changed));
                    if now.is_none() {
                        d.force_dirty();
                    }
                }
            }
            Msg::Dialog(r) => self.on_dialog(r, frame),
            Msg::Op { key, result, eol } => {
                self.op_running = false;
                self.on_op(key, result, eol);
            }
            Msg::Search(m) => self.on_search(m),
            Msg::Folder(m) => self.folder.on_msg(m),
            Msg::Dir(m) => self.tree.on_msg(m),
            Msg::Backup(r) => self.on_backup(r),
        }
    }

    fn on_search(&mut self, m: SearchMsg) {
        let active = self.ws.active_doc().map(Document::key);
        match m {
            SearchMsg::Found { id, new, total, done } => self.find.on_found(id, new, total, done),
            SearchMsg::Jump { id, key, found } => {
                if !self.find.is_current_jump(id) || active != Some(key) {
                    return;
                }
                self.find.not_found = found.is_none();
                if let (Some((r, wrapped)), Some((tab, _))) = (found, self.ws.active_mut()) {
                    self.find.wrapped = wrapped;
                    tab.view.set_selections(vec![Selection {
                        anchor: r.start,
                        head: r.end,
                    }]);
                }
            }
            SearchMsg::ReplaceOne { id, key, edit } => {
                if !self.find.is_current_jump(id) || active != Some(key) {
                    return;
                }
                if let Some(e) = edit {
                    let end = e.range.start + e.insert.len();
                    if !self.apply_edits(&[e], vec![Selection::caret(end)]) {
                        return;
                    }
                }
                self.jump(true);
            }
            SearchMsg::ReplaceAll { id, key, edits } => {
                if !self.find.is_current_jump(id) {
                    return;
                }
                let Some(edits) = edits else { return };
                if active != Some(key) {
                    self.toasts.error(self.lang.t(T::DocumentChanged));
                    return;
                }
                let n = edits.len();
                if n > 0 {
                    let caret = self.ws.active_tab().map_or(0, |t| t.view.primary().head);
                    let after = Selection::caret(crate::diff::map_pos(caret, &edits));
                    if !self.apply_edits(&edits, vec![after]) {
                        return;
                    }
                }
                self.toasts
                    .info(fill(self.lang.t(T::ReplacedCount), &[&crate::i18n::number(n)]));
            }
        }
    }

    fn shortcuts(&mut self, ctx: &Context, frame: &Frame) {
        // Kipsel pencere veya palet açıkken tuşlar onlarındır.
        if self.has_modal() || self.quit == Quit::Finishing {
            return;
        }
        let text = ctx.text_edit_focused();
        let cmds = ctx.input_mut(|i| commands::take_shortcuts(&mut i.events, text));
        for c in cmds {
            // Önceki kısayol bir pencere açtıysa kalanlar uygulanmaz.
            if !self.has_modal() {
                self.run(c, ctx, frame);
            }
        }
    }

    fn watch_disk(&mut self, ctx: &Context) {
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let files = self
            .ws
            .docs
            .values()
            .filter(|d| !d.loading)
            .filter_map(|d| Some((d.id, d.path.clone()?, d.stamp?)))
            .collect();
        let gained = focused && !self.was_focused;
        self.watcher.update(files, focused, gained);
        if gained {
            self.tree.refresh(&self.jobs);
        }
        self.was_focused = focused;
    }

    fn sync_settings(&mut self, ctx: &Context) {
        if self.applied_theme != Some(self.settings.theme) {
            let (pref, window) = match self.settings.theme {
                ThemePref::System => (egui::ThemePreference::System, egui::SystemTheme::SystemDefault),
                ThemePref::Light => (egui::ThemePreference::Light, egui::SystemTheme::Light),
                ThemePref::Dark => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
            };
            ctx.set_theme(pref);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(window));
            self.applied_theme = Some(self.settings.theme);
        }
        // Kaydırıcı sürüklenirken sürekli yazma.
        if self.settings != self.saved_settings && !ctx.input(|i| i.pointer.any_down()) {
            self.lang = self.settings.language.resolve();
            self.saved_settings = self.settings.clone();
            if self.settings_writable
                && let Err(e) = settings::save(&self.data_dir.join("settings.toml"), &self.settings)
            {
                self.toasts
                    .error(fill(self.t(T::SettingsUnreadable), &[&e.to_string()]));
            }
        }
    }

    fn sync_title(&mut self, ctx: &Context) {
        let title = self.ws.active_doc().map_or_else(String::new, |d| {
            let mark = if d.is_dirty() { "● " } else { "" };
            let path = d.path.as_ref().map(|p| p.to_string_lossy().into_owned());
            format!("{mark}{} - Rustpad++", path.unwrap_or_else(|| self.doc_name(d)))
        });
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Sekmede görünen ad.
    pub fn doc_name(&self, d: &Document) -> String {
        d.file_name()
            .unwrap_or_else(|| fill(self.t(T::Untitled), &[&d.untitled.to_string()]))
    }

    fn remember_window(&mut self, ctx: &Context) {
        ctx.input(|i| {
            let v = i.viewport();
            if let Some(m) = v.maximized {
                self.state.maximized = m;
            }
            if let Some(r) = v.inner_rect
                && !self.state.maximized
                && v.fullscreen != Some(true)
                && v.minimized != Some(true)
            {
                self.state.window = Some([r.width(), r.height()]);
            }
        });
    }

    pub fn save_state(&mut self) {
        if self.state_writable {
            let path = self.data_dir.join("state.toml");
            if let Err(e) = self.state.save_merged(&path) {
                self.toasts
                    .error(fill(self.lang.t(T::SettingsUnreadable), &[&e.to_string()]));
            }
        }
    }

    pub fn has_modal(&self) -> bool {
        !self.prompts.is_empty() || self.pick.is_some() || self.goto_input.is_some()
    }

    /// Yolu açar: klasörse kenar paneline, olmayan dosyaysa yeni belgeye.
    pub fn open_target(&mut self, path: PathBuf, goto: Option<Goto>) {
        // Ayraçlar ve `..` düzelsin; başlıkta ve son dosyalarda bu yol görünür.
        let path = std::path::absolute(&path).unwrap_or(path);
        self.open_with(path, goto, IfMissing::Create);
    }

    pub fn set_folder(&mut self, path: PathBuf) {
        self.tree.set_root(Some(path), &self.jobs);
        self.settings.sidebar = true;
        self.backup.touch();
    }
}

/// Komut satırındaki 1 tabanlı konum.
pub fn target_goto(line: Option<usize>, column: Option<usize>) -> Option<Goto> {
    line.map(|l| Goto::Line(l - 1, column.map_or(0, |c| c - 1)))
}

/// CR-only belgeler bellekte LF tutulur.
pub fn memory_eol(e: Eol) -> Eol {
    if e == Eol::Cr { Eol::Lf } else { e }
}

pub fn parent_dir(p: Option<&Path>) -> Option<PathBuf> {
    p?.parent().map(Path::to_path_buf)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, frame: &mut Frame) {
        let acted = ctx.input(|i| {
            i.events.iter().any(|e| {
                !matches!(
                    e,
                    Event::PointerMoved(_) | Event::MouseMoved(_) | Event::PointerGone
                )
            })
        });
        if acted {
            self.backup.touch();
        }
        self.pump(ctx, frame);
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        for f in dropped {
            self.open_target(f.path().to_path_buf(), None);
        }
        self.shortcuts(ctx, frame);
        self.lifecycle(ctx, frame);
        self.watch_disk(ctx);
        self.remember_window(ctx);
        if let Some(d) = self.toasts.expire() {
            ctx.request_repaint_after(d);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let ctx = ui.ctx().clone();
        self.show(ui);
        for c in std::mem::take(&mut self.queue) {
            self.run(c, &ctx, frame);
            ctx.request_repaint();
        }
        for (p, a) in std::mem::take(&mut self.answers) {
            self.answer(p, a, &ctx, frame);
            ctx.request_repaint();
        }
        if let Some(r) = self.dialog_request.take() {
            self.dialog(r, frame);
        }
        if !std::mem::replace(&mut self.preloaded, true) {
            std::thread::spawn(rp_syntax::preload);
        }
        self.sync_settings(&ctx);
        self.sync_title(&ctx);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        theme::palette(visuals.dark_mode).panel.to_normalized_gamma_f32()
    }
}
