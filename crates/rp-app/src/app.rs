//! Uygulama durumu, ileti pompası ve kare döngüsü.
use crate::cli::OpenTarget;
use crate::commands::{self, Cmd};
use crate::compare::Compare;
use crate::diff::Remap;
use crate::documents::{DiskAlert, DocId, DocKey, Document, Goto, IfMissing, Workspace};
use crate::files::{DialogRequest, Dialogs, Watcher};
use crate::folder_search::FolderSearch;
use crate::i18n::{Lang, T, fill};
use crate::input::KeyOrder;
use crate::instance::{Request, Server};
use crate::jobs::{Jobs, Msg};
use crate::lifecycle::{Backup, Quit};
use crate::pick::{Pick, PickAction};
use crate::prompts::{Answer, Prompt};
use crate::quick::Quick;
use crate::relocate::{Item, Relocations, Step, Target};
use crate::rename::Renaming;
use crate::sealing::Sealing;
use crate::search::{Find, SearchMsg};
use crate::session::Session;
use crate::settings::{self, MachineState, Problem, Settings, ThemePref};
use crate::sidebar::Tree;
use crate::snippets::Snippets;
use crate::toasts::Toasts;
use crate::ui::MenuKeys;
use crate::ui::quick_panel::QuickArea;
use crate::ui::settings_page::SettingsUi;
use crate::ui::terminal_panel::Terminals;
use crate::{fonts, theme};
use eframe::Frame;
use egui::{Context, Event, ViewportCommand};
use rp_editor::{EditSpan, EditorOptions};
use rp_text::{Edit, EditError, Eol, Selection, Snapshot};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

pub struct Config {
    pub data_dir: PathBuf,
    pub targets: Vec<OpenTarget>,
    pub dialogs: Box<dyn Dialogs>,
    pub watch_interval: Duration,
    /// Sonraki açılışların dosyalarını bu pencereye getiren kanal.
    pub server: Option<Server>,
}

/// Düzenlemeden önceki konumlar.
pub struct Places {
    key: DocKey,
    text: Snapshot,
    /// Bölme, yer imleri ve seçimler (sonuncusu birincil).
    views: Vec<(usize, Vec<usize>, Vec<Selection>)>,
    bounds: Option<std::ops::Range<usize>>,
}

impl Places {
    pub fn positions(&self) -> Vec<usize> {
        let ends = |s: &Selection| [s.anchor, s.head];
        let views = self.views.iter();
        let mut out: Vec<usize> = views
            .flat_map(|(_, b, s)| b.iter().copied().chain(s.iter().flat_map(ends)))
            .collect();
        out.extend(self.bounds.iter().flat_map(|b| [b.start, b.end]));
        out
    }
}

/// Programı başlatan işlev; testler gerçek pencere açmasın diye değiştirilebilir.
pub type TerminalLauncher = Box<dyn FnMut(&crate::terminal::Plan) -> std::io::Result<()>>;
pub type Launcher = Box<dyn FnMut(&crate::run::Plan, &str, &str) -> std::io::Result<()>>;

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
    /// Son klasörde değiştirmenin geri alınması istendi.
    pub undo_replace: bool,
    pub files: crate::quick_open::Files,
    pub outline: crate::outline::Outline,
    /// Açık Git değişikliği penceresi.
    pub peek: Option<crate::git::Peek>,
    pub tree: Tree,
    pub quick: Quick,
    pub completion: crate::complete::Completion,
    pub snippets: crate::snippets::Snippets,
    pub macros: crate::macros::Macros,
    pub git: crate::git::Git,
    pub scm: crate::scm::Scm,
    pub history: crate::history::History,
    /// Kolay erişim listesinin son karedeki yeri; bırakılan dosyalar oraya eklenir.
    pub quick_area: QuickArea,
    pub sealing: Sealing,
    /// Panelden istenen dosya penceresi; çerçeve gerektiğinden sonraki karede açılır.
    pub quick_dialog: Option<crate::files::DialogRequest>,
    pub pick: Option<Pick>,
    pub prompts: VecDeque<Prompt>,
    /// Açıksa "satıra git" kutusunun metni.
    pub goto_input: Option<String>,
    pub renaming: Option<Renaming>,
    pub settings_open: bool,
    pub settings_ui: SettingsUi,
    pub about_open: bool,
    pub updates: crate::update::Updates,
    /// Açıksa çalıştırma komutları penceresinin satırları.
    pub run_rows: Option<Vec<crate::ui::run_page::Row>>,
    pub toasts: Toasts,
    pub backup: Backup,
    pub quit: Quit,
    /// Sırayla kapatılacak ve kaydedilecek belgeler.
    pub close_queue: VecDeque<DocId>,
    pub save_queue: VecDeque<DocId>,
    /// Kaydı bitince çalıştırılacak belge.
    pub run_after_save: Option<DocId>,
    pub launcher: Launcher,
    pub open_terminal: TerminalLauncher,
    pub terminals: Terminals,
    pub closed: Vec<PathBuf>,
    pub watcher: Watcher,
    was_focused: bool,
    /// Arayüzde tıklanan komutlar; kare sonunda çalışır.
    pub queue: Vec<Cmd>,
    /// Arayüzden gelen, `Frame` gerektiren istekler.
    pub dialog_request: Option<DialogRequest>,
    pub answers: Vec<(Prompt, Answer)>,
    pub focus_editor: bool,
    /// Bu karede bir editör odaktaydı.
    pub editor_focused: Option<egui::Id>,
    pub op_running: bool,
    pub relocations: Relocations,
    pub compare: Option<Compare>,
    pub next_compare: u64,
    pub compare_ignore_space: bool,
    /// Bundan büyük blokların satırları arka planda eşlenir.
    pub remap_inline: usize,
    /// Bu karede işlenen ya da sonraki karelere kalan tuşlar var.
    pub input_busy: bool,
    pub menu: MenuKeys,
    pub scroll_to_tab: bool,
    pub data_dir: PathBuf,
    /// Dil tanımları ilk kareden sonra arka planda yüklenir.
    preloaded: bool,
    title: String,
    applied_theme: Option<ThemePref>,
    applied_font: String,
    font_version: u32,
}

impl App {
    pub fn new(ctx: &Context, cfg: Config) -> Self {
        let (jobs, rx) = Jobs::new(ctx.clone());
        let loaded = settings::load::<Settings>(&cfg.data_dir.join("settings.toml"));
        let mut settings = loaded.value;
        settings.sanitize();
        let state = settings::load::<MachineState>(&cfg.data_dir.join("state.toml"));
        let lang = settings.language.resolve();
        fonts::install(ctx, &settings.font);
        commands::set_shortcuts(&settings.keys);
        theme::install(ctx, settings.theme);
        ctx.add_plugin(KeyOrder::default());
        let (session, manifest, session_error) = match Session::open(&cfg.data_dir.join("backup")) {
            Ok((s, m)) => (Some(s), m, None),
            Err(e) => (None, Default::default(), Some(e.to_string())),
        };
        let (quick, quick_problem) = Quick::load(cfg.data_dir.join("quick-access.json"));
        let (snippets, snippet_problem) = Snippets::load(cfg.data_dir.join("snippets.toml"));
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
            undo_replace: false,
            files: Default::default(),
            outline: Default::default(),
            peek: None,
            tree: Tree::default(),
            quick,
            completion: Default::default(),
            snippets,
            macros: Default::default(),
            git: Default::default(),
            scm: Default::default(),
            history: Default::default(),
            quick_area: QuickArea::default(),
            sealing: Sealing::default(),
            quick_dialog: None,
            pick: None,
            prompts: VecDeque::new(),
            goto_input: None,
            renaming: None,
            settings_open: false,
            settings_ui: SettingsUi::default(),
            about_open: false,
            updates: Default::default(),
            run_rows: None,
            toasts: Toasts::default(),
            backup: Backup::new(session),
            quit: Quit::No,
            close_queue: VecDeque::new(),
            save_queue: VecDeque::new(),
            run_after_save: None,
            launcher: Box::new(crate::run::launch),
            open_terminal: Box::new(crate::terminal::launch),
            terminals: Terminals::default(),
            closed: vec![],
            was_focused: true,
            queue: vec![],
            dialog_request: None,
            answers: vec![],
            focus_editor: true,
            editor_focused: None,
            op_running: false,
            relocations: Relocations::default(),
            compare: None,
            next_compare: 0,
            compare_ignore_space: false,
            remap_inline: 1024 * 1024,
            input_busy: false,
            menu: MenuKeys::default(),
            scroll_to_tab: true,
            data_dir: cfg.data_dir,
            preloaded: false,
            title: String::new(),
            applied_theme: None,
            applied_font: String::new(),
            font_version: 0,
        };
        app.applied_font.clone_from(&app.settings.font);
        app.ws.set_new_format(app.settings.new_format());
        if let Some(s) = cfg.server {
            s.run(app.jobs.clone());
        }
        for problem in [loaded.problem, state.problem, snippet_problem]
            .into_iter()
            .flatten()
        {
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
        if let Some(p) = quick_problem {
            let text = match p {
                Ok(p) => fill(app.t(T::QuickCorrupt), &[&p.to_string_lossy()]),
                Err(e) => fill(app.t(T::QuickFailed), &[&e.to_string()]),
            };
            app.toasts.error(text);
        }
        app.quick.check(&app.jobs);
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
            indent_guides: self.settings.indent_guides,
            folding: self.settings.folding,
            line_numbers: self.settings.line_numbers,
            minimap: self.settings.minimap,
            read_only: doc.read_only(),
            stick_to_end: doc.follow,
            log_levels: doc.follow || matches!(doc.hl.language().name, "Log" | "Syslog"),
            eol: memory_eol(doc.format.eol),
            font_version: self.font_version,
            line_height: self.settings.line_height,
            highlight_line: self.settings.highlight_line,
            caret_blink: self.settings.caret_blink,
            caret_width: f32::from(self.settings.caret_width),
            ruler: self.settings.ruler,
            auto_indent: self.settings.auto_indent,
            auto_close: self.settings.auto_close,
        }
    }

    /// `pane` içindeki görünümün yaptığı düzenlemeleri diğer görünüme ve aramaya yansıtır.
    pub fn after_edit(&mut self, pane: usize, before: DocKey) -> Vec<Vec<EditSpan>> {
        if let Some(d) = self.ws.docs.get_mut(&before.id)
            && d.generation == before.generation
        {
            d.follow_eol(before.revision);
        }
        let tabs = self.ws.panes.get_mut(pane).map(|p| &mut p.tabs);
        let Some(tab) = tabs.and_then(|t| t.iter_mut().find(|t| t.doc == before.id)) else {
            return vec![];
        };
        let steps = tab.view.take_edit_spans();
        for step in &steps {
            self.ws.rebase_others(pane, before.id, step);
            self.find.on_edit(before, step);
        }
        self.extend_relocations(pane, before, &steps);
        self.move_snippet(before.id, &steps);
        if !steps.is_empty() {
            self.backup.touch();
        }
        steps
    }

    /// Etkin belgenin görünümlerindeki konumlar.
    pub fn places(&self) -> Option<Places> {
        let id = self.ws.active_id()?;
        let doc = self.ws.docs.get(&id)?;
        let mut views = vec![];
        for (i, p) in self.ws.panes.iter().enumerate() {
            for t in p.tabs.iter().filter(|t| t.doc == id) {
                let mut selections = t.view.selections().to_vec();
                selections.retain(|s| *s != t.view.primary());
                selections.push(t.view.primary());
                views.push((i, t.view.bookmarks().to_vec(), selections));
            }
        }
        Some(Places {
            key: doc.key(),
            text: doc.buffer.snapshot(),
            views,
            bounds: self.find.bounds_for(doc.key()),
        })
    }

    /// Binlerce değişiklik tek düzenlemede toplandıysa, editörün bloğun ucuna taşıdığı yer imlerini,
    /// diğer bölmenin imleçlerini ve arama aralığını kendi satırlarına koyar.
    pub fn remap(&mut self, old: &Places, step: &[EditSpan], known: &[(usize, usize)]) {
        let Some(doc) = self.ws.docs.get(&old.key.id) else {
            return;
        };
        let after = doc.buffer.snapshot();
        let m = Remap::new(step, &old.text, &after, known);
        let positions = old.positions();
        if !positions.iter().any(|&p| m.is_inside(p)) {
            return;
        }
        let id = old.key.id;
        let inline = m.cost(&positions) <= self.remap_inline;
        let now = |p: usize| inline || !m.is_inside(p);
        let mut later = vec![];
        for (pane, marks, selections) in &old.views {
            let moving = *pane == self.ws.focused || self.relocations.has_carets(id, *pane);
            let tabs = &mut self.ws.panes[*pane].tabs;
            for t in tabs.iter_mut().filter(|t| t.doc == id) {
                let (near, far): (Vec<usize>, Vec<usize>) = marks.iter().partition(|p| now(**p));
                t.view
                    .set_bookmarks(near.into_iter().map(|p| m.map(p, true)).collect());
                if !far.is_empty() {
                    later.push(Item {
                        target: Target::Marks { pane: *pane },
                        places: far.into_iter().map(|p| (p, true)).collect(),
                    });
                }
                // Düzenlemeyi yapan görünümün imleci zaten doğru yerdedir.
                if moving {
                    continue;
                }
                // Seçim, kenarına eklenen metni içine almaz.
                let ends = |s: &Selection| [(s.anchor, s.anchor < s.head), (s.head, s.head < s.anchor)];
                let places: Vec<_> = selections.iter().flat_map(ends).collect();
                if places.iter().all(|p| now(p.0)) {
                    let to = |p: &[(usize, bool); 2]| Selection {
                        anchor: m.map(p[0].0, p[0].1),
                        head: m.map(p[1].0, p[1].1),
                    };
                    t.view
                        .set_selections(places.as_chunks::<2>().0.iter().map(to).collect());
                } else {
                    let shown = t.view.selections().to_vec();
                    later.push(Item {
                        target: Target::Carets { pane: *pane, shown },
                        places,
                    });
                }
            }
        }
        if let Some(b) = old.bounds.as_ref().filter(|_| !self.relocations.has_bounds(id)) {
            if now(b.start) && now(b.end) {
                let start = m.map(b.start, true);
                self.find.bounds = Some(start..m.map(b.end, false).max(start));
            } else if let Some(shown) = self.find.bounds_for(old.key) {
                later.push(Item {
                    target: Target::Bounds { shown },
                    places: vec![(b.start, true), (b.end, false)],
                });
            }
        }
        if !later.is_empty() {
            let step = Step::Mapped {
                spans: step.to_vec(),
                before: old.text.clone(),
                after: after.clone(),
                known: known.to_vec(),
            };
            self.relocate(old.key, later, step, after);
        }
    }

    /// Düzenlemeleri etkin görünüm üzerinden uygular.
    pub fn apply_edits(&mut self, edits: &[Edit], after: Vec<Selection>) -> bool {
        self.apply_mapped(edits, after, vec![])
    }

    /// `known`: yeni yeri kesin bilinen konumlar.
    pub fn apply_mapped(
        &mut self,
        edits: &[Edit],
        after: Vec<Selection>,
        known: Vec<(usize, usize)>,
    ) -> bool {
        if self.refuse_edit() {
            return false;
        }
        let places = self.places();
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
                let steps = self.after_edit(pane, key);
                if let (Some(p), [step]) = (places, steps.as_slice()) {
                    if let Some(d) = self.ws.docs.get_mut(&key.id) {
                        d.add_moves(key.revision, known);
                    }
                    let known = self.ws.docs.get(&key.id).map(|d| d.moves_from(key.revision));
                    self.remap(&p, step, &known.unwrap_or_default());
                }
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
            EditError::InvalidEdits => fill(self.t(T::OperationFailed), &[self.t(T::InternalError)]),
        };
        self.toasts.error(text);
    }

    fn pump(&mut self, ctx: &Context, frame: &Frame) {
        self.check_relocations();
        #[cfg(target_os = "macos")]
        {
            for path in crate::macos::take_opened(ctx) {
                self.open_target(path, None);
                self.backup.touch();
                ctx.request_repaint();
            }
            if crate::macos::take_quit() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Open(r) => self.on_request(r, ctx),
                msg => self.on_msg(msg, frame),
            }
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
                for (id, path, old, now) in changes {
                    let Some(d) = self.ws.docs.get_mut(&id) else {
                        continue;
                    };
                    // Denetim sürerken belge kaydedildiyse ya da adı değiştiyse sonuç eskidir.
                    if d.stamp != Some(old)
                        || d.path.as_ref() != Some(&path)
                        || d.saving.is_some()
                        || d.loading
                    {
                        continue;
                    }
                    if d.follow && !d.is_dirty() {
                        self.on_followed(id, now);
                        continue;
                    }
                    // Git işlemi bitince belgeye yeniden bakılır; arada dosya bir an silinmiş görünebilir.
                    if (now.is_none() || !d.is_dirty()) && self.scm.is_changing(&path) {
                        continue;
                    }
                    // Dışarıda silinip hemen yeniden yazılan dosya; yeni hali sonraki denetimde gelir.
                    if now.is_none() && path.exists() {
                        continue;
                    }
                    // Yüklenemeyen sürüm için yeniden denenmez; uyarı kalır.
                    let alert = Some(now.map_or(DiskAlert::Deleted, DiskAlert::Changed));
                    let fresh = std::mem::replace(&mut d.alert, alert) != alert;
                    if now.is_none() {
                        d.force_dirty();
                    } else if fresh && self.settings.auto_reload && !d.is_dirty() {
                        self.reload(id, None);
                    }
                }
            }
            Msg::Grown { key, result } => self.on_grown(key, result),
            Msg::Filtered(r) => self.on_filtered(r),
            Msg::Table(m) => self.on_table(m),
            Msg::Tree(m) => self.on_tree(m),
            Msg::Http(m) => self.on_http(m),
            Msg::Git(m) => self.on_git(m),
            Msg::Scm(m) => self.on_scm(m),
            Msg::Update(m) => self.on_update(m),
            Msg::Words(w) => {
                self.on_words(w);
            }
            Msg::Dialog(r) => self.on_dialog(r, frame),
            Msg::Op { key, result, eol } => {
                self.op_running = false;
                self.on_op(key, result, eol);
            }
            Msg::Relocated { id, result } => self.on_relocated(id, result),
            Msg::Compared { id, options, result } => self.on_compared(id, options, result),
            Msg::Search(m) => self.on_search(m),
            Msg::Folder(m) => self.folder.on_msg(m),
            Msg::Files(m) => self.on_files(m),
            Msg::Outlined(m) => self.on_outlined(m),
            Msg::FolderReplace(m) => self.on_folder_replace(m, frame),
            Msg::Dir(m) => self.tree.on_msg(m),
            Msg::Quick(s) => self.quick.on_states(s),
            Msg::Sealed { path, asked, result } => self.on_sealed(path, asked, result),
            Msg::Backup(r) => self.on_backup(r),
            Msg::Open(_) => {}
        }
    }

    /// Başka süreç dosyalarını bu pencereye gönderdi.
    fn on_request(&mut self, r: Request, ctx: &Context) {
        // Kapanmakta olan pencereye açılan dosya kaybolurdu; gönderen kendi penceresini açar.
        // Kapatma isteği bu karede de gelmiş olabilir.
        let closing = self.quit != Quit::No || ctx.input(|i| i.viewport().close_requested());
        if closing || !r.take() {
            return;
        }
        for t in r.targets {
            self.open_target(t.path, target_goto(t.line, t.column));
        }
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn on_search(&mut self, m: SearchMsg) {
        let active = self.ws.active_doc().map(Document::key);
        match m {
            SearchMsg::Found {
                id,
                new,
                marks,
                total,
                done,
            } => self.find.on_found(id, new, marks, total, done),
            SearchMsg::Window { id, pane, pieces } => self.find.on_window(id, pane, pieces),
            SearchMsg::Jump { id, key, found } => {
                if !self.find.is_current_jump(id) || active != Some(key) {
                    return;
                }
                self.find.not_found = found.is_none();
                if let (Some((r, wrapped)), Some((tab, _))) = (found, self.ws.active_mut()) {
                    self.find.wrapped = wrapped;
                    self.find.seen = Some((tab.doc, r.clone()));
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
            SearchMsg::ReplaceAll {
                id,
                key,
                result,
                positions,
            } => {
                if !self.find.is_current_jump(id) {
                    return;
                }
                let Some(r) = result else { return };
                if active != Some(key) {
                    self.toasts.error(self.lang.t(T::DocumentChanged));
                    return;
                }
                let n = r.count;
                if n > 0 {
                    // Tarama sürerken taşınan imleç listede yoktur; `Remap` onu satırında tutar.
                    let caret = self.ws.active_tab().map_or(0, |t| t.view.primary().head);
                    let known: Vec<_> = positions.into_iter().zip(r.positions).collect();
                    let place = known.iter().find(|k| k.0 == caret).map(|k| k.1);
                    let before = self.places();
                    let start = Selection::caret(place.unwrap_or(0));
                    if !self.apply_mapped(&r.edits, vec![start], known) {
                        return;
                    }
                    if let (None, Some(p), Some((tab, doc))) = (place, before, self.ws.active_mut()) {
                        let spans: Vec<_> = r.edits.iter().map(EditSpan::from).collect();
                        let after = doc.buffer.snapshot();
                        let to = Remap::new(&spans, &p.text, &after, &[]).map(caret, false);
                        tab.view.set_selections(vec![Selection::caret(to)]);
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
        if self.capture_key(ctx) {
            return;
        }
        let text = ctx.text_edit_focused();
        let shell = self.terminals.focused && self.terminals.open;
        let cmds = ctx.input_mut(|i| {
            if shell {
                commands::take_shell_shortcuts(&mut i.events)
            } else {
                commands::take_shortcuts(&mut i.events, text)
            }
        });
        // Ayarlar sayfasında belge görünmez; komutlar da ona işlemez.
        if self.settings_open {
            if cmds.contains(&Cmd::Settings) {
                self.close_settings();
            }
            return;
        }
        for c in cmds {
            // Önceki kısayol bir pencere açtıysa kalanlar uygulanmaz.
            if !self.has_modal() {
                self.run(c, ctx, frame);
            }
        }
    }

    fn watch_disk(&mut self, ctx: &Context) {
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let (mut files, mut followed) = (vec![], vec![]);
        for d in self.ws.docs.values().filter(|d| !d.loading) {
            if let (Some(path), Some(stamp)) = (d.path.clone(), d.stamp) {
                let list = if d.follow { &mut followed } else { &mut files };
                list.push((d.id, path, stamp));
            }
        }
        let gained = focused && !self.was_focused;
        self.watcher.update(files, followed, focused, gained);
        if gained {
            self.scm.refresh();
            self.tree.refresh(&self.jobs);
            let r = self.quick.refresh();
            self.quick_done(r);
        }
        self.was_focused = focused;
    }

    fn sync_settings(&mut self, ctx: &Context) {
        // Tema listesinde gezinirken seçili satır denenir; vazgeçilince ayardaki geri gelir.
        let theme = match self.pick.as_ref().and_then(Pick::action) {
            Some(PickAction::Theme(t)) => t,
            _ => self.settings.theme,
        };
        if self.applied_theme != Some(theme) {
            let window = theme::apply(ctx, theme);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(window));
            self.applied_theme = Some(theme);
            ctx.request_repaint();
        }
        if self.applied_font != self.settings.font {
            fonts::install(ctx, &self.settings.font);
            self.applied_font.clone_from(&self.settings.font);
            self.font_version += 1;
            ctx.request_repaint();
        }
        // Kaydırıcı sürüklenirken sürekli yazma.
        if self.settings != self.saved_settings && !ctx.input(|i| i.pointer.any_down()) {
            self.lang = self.settings.language.resolve();
            commands::set_shortcuts(&self.settings.keys);
            self.ws.set_new_format(self.settings.new_format());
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
        if let Some(o) = &d.base_of {
            return match &o.commit {
                Some(c) => format!("{} ({c})", o.name),
                None => fill(self.t(T::LastCommitOf), &[&o.name]),
            };
        }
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
        !self.prompts.is_empty()
            || self.pick.is_some()
            || self.goto_input.is_some()
            || self.renaming.is_some()
            || self.about_open
            || self.updates.open
    }

    /// Yolu açar: klasörse kenar paneline, olmayan dosyaysa yeni belgeye.
    pub fn open_target(&mut self, path: PathBuf, goto: Option<Goto>) {
        // Dosya türü seçiminin örneği: sayfa açık kalır ve yeni durumu gösterir.
        #[cfg(windows)]
        if crate::filetypes::is_sample(&path) {
            self.settings_ui.refresh_types();
            return;
        }
        self.close_settings();
        // Ayraçlar ve `..` düzelsin; başlıkta ve son dosyalarda bu yol görünür.
        let path = std::path::absolute(&path).unwrap_or(path);
        self.open_with(path, goto, IfMissing::Create);
    }

    pub fn set_folder(&mut self, path: PathBuf) {
        self.tree.set_root(Some(path), &self.jobs);
        self.folder.root = None;
        self.folder.clear();
        self.settings.sidebar = true;
        self.settings.sidebar_view = crate::settings::SidebarView::Folder;
        self.backup.touch();
    }
}

/// Komut satırındaki 1 tabanlı konum.
pub fn target_goto(line: Option<usize>, column: Option<usize>) -> Option<Goto> {
    line.map(|l| Goto::Column(l - 1, column.map_or(0, |c| c - 1)))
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
        let keys = ctx.plugin::<KeyOrder>();
        let (busy, waiting) = {
            let k = keys.lock();
            (k.busy, k.is_waiting())
        };
        self.input_busy = busy;
        if waiting || (busy && self.quit != Quit::No) {
            // Bekleyen tuşlar ve bunların işlenmesini bekleyen çıkış için.
            ctx.request_repaint();
        }
        self.pump(ctx, frame);
        self.ask_changed();
        self.reap_terminals();
        self.restart_run(ctx);
        if let Some(d) = self.quick_dialog.take() {
            self.dialog(d, frame);
        }
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !dropped.is_empty() {
            let paths = dropped.iter().map(|f| f.path().to_path_buf()).collect();
            self.drop_files(paths, crate::ui::quick_panel::drop_position(ctx));
        }
        // Terminaldeyken Alt+harf kabuğundur.
        if !self.settings_open && !self.terminals.focused {
            self.menu_keys(ctx);
        }
        self.pump_macro(ctx);
        self.shortcuts(ctx, frame);
        self.lifecycle(ctx, frame);
        self.save_snippets();
        self.sync_updates();
        self.sync_git();
        self.sync_scm(ctx);
        self.sync_history();
        self.sync_folder();
        self.sync_outline();
        self.watch_disk(ctx);
        self.remember_window(ctx);
        if let Some(d) = self.toasts.expire() {
            ctx.request_repaint_after(d);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let ctx = ui.ctx().clone();
        self.editor_focused = None;
        self.terminals.focused = false;
        self.show(ui);
        for c in std::mem::take(&mut self.queue) {
            self.run(c, &ctx, frame);
            ctx.request_repaint();
        }
        for (p, a) in std::mem::take(&mut self.answers) {
            self.answer(p, a, &ctx, frame);
            ctx.request_repaint();
        }
        if std::mem::take(&mut self.undo_replace) {
            self.undo_folder_replace(frame);
        }
        if let Some(r) = self.dialog_request.take() {
            self.dialog(r, frame);
        }
        if !std::mem::replace(&mut self.preloaded, true) {
            std::thread::spawn(rp_syntax::preload);
        }
        self.sync_settings(&ctx);
        self.sync_title(&ctx);
        let keys = ctx.plugin::<KeyOrder>();
        let mut keys = keys.lock();
        keys.editor = self.editor_focused;
        keys.target = self.input_target();
        keys.moving = self.focus_editor && !self.has_modal()
            || self.find.focus
            || self.terminals.focus && self.terminals.open && !self.has_modal()
            || self.menu.is_moving();
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}
