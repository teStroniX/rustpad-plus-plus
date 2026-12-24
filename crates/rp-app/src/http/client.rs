//! Bir sekmenin istekleri: seçim, form, gönderim sırası ve gelen yanıtlar.
//!
//! Alınan değişkenler ve çerezler yalnızca bellekte durur; sekmeyle birlikte silinir.
use super::check::{self, Checked};
use super::send::{self, Failure, Handle, Response};
use super::{Draft, File, MAX_FILE, Pairs, Row, Scope};
use crate::app::{App, memory_eol};
use crate::commands::Cmd;
use crate::documents::{DocKey, Document, Tab};
use crate::i18n::{T, fill};
use crate::jobs::{Jobs, Msg};
use crate::ui::preview::{Kind, Mode};
use egui::Context;
use rp_editor::{Command, EditorView};
use rp_syntax::{Highlighter, Language, PLAIN_TEXT};
use rp_text::{Buffer, Edit, Eol, Selection, Snapshot};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Yanıtta renklendirilen en büyük gövde.
const MAX_COLORED: usize = 5 << 20;

/// Okunaklı yanıt gövdesi; editörün kendi görünümüyle çizilir.
pub struct Shown {
    pub view: EditorView,
    pub buffer: Buffer,
    pub hl: Highlighter,
}

pub struct Outcome {
    pub result: Result<Response, Failure>,
    pub checks: Vec<Checked>,
    pub shown: Option<Shown>,
}

impl Outcome {
    pub fn is_ok(&self) -> bool {
        let sent = self
            .result
            .as_ref()
            .is_ok_and(|r| r.status < 400 || !self.checks.is_empty());
        sent && self.checks.iter().all(|c| c.ok)
    }
}

/// Arka plandan gelen sonuç.
pub struct HttpMsg {
    id: u64,
    done: Done,
}

enum Done {
    Sent(Box<Sent>),
    Envs(Vec<(String, Pairs)>),
    Crashed,
}

struct Sent {
    result: Result<Response, Failure>,
    checks: Vec<Checked>,
    sets: Pairs,
    jar: String,
    envs: Vec<(String, Pairs)>,
    text: Option<(Buffer, Language)>,
}

struct Running {
    id: u64,
    index: usize,
    /// Sırada bekleyen istekler.
    queue: Vec<usize>,
    handle: Handle,
    since: Instant,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.handle.cancel();
    }
}

struct Parsed {
    key: DocKey,
    text: String,
    file: File,
}

#[derive(Default)]
pub struct Client {
    parsed: Option<Parsed>,
    pub selected: usize,
    /// Formdaki içerik; yarım kalan satırlar belgeye yazılmaz ama burada durur.
    pub draft: Draft,
    pub params: Pairs,
    form: Option<(DocKey, usize)>,
    pub outcomes: Vec<Option<Outcome>>,
    pub vars: Pairs,
    jar: String,
    pub envs: Vec<(String, Pairs)>,
    pub env: Option<String>,
    env_job: Option<u64>,
    running: Option<Running>,
    /// Yanıt gövdesi klavye odağında.
    pub response_focused: bool,
    pub look: crate::ui::http_view::Look,
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn load_envs(dir: Option<&Path>) -> Vec<(String, Pairs)> {
    let names = ["http-client.env.json", "http-client.private.env.json"];
    super::environments(names.map(|n| {
        let path = dir?.join(n);
        let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
        small.then(|| std::fs::read_to_string(path).ok())?
    }))
}

/// İsteklerin yeni sıraları; metni değişmeyenler ve sayıları tutuyorsa aradakiler korunur.
fn moved(old: &Parsed, text: &str, new: &File) -> Vec<Option<usize>> {
    let (a, b) = (&old.file.requests, &new.requests);
    let same = |x: &super::Request, y: &super::Request| old.text[x.block.clone()] == text[y.block.clone()];
    let head = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    let most = a.len().min(b.len()) - head;
    let tail = a.iter().rev().zip(b.iter().rev()).take(most);
    let tail = tail.take_while(|(x, y)| same(x, y)).count();
    let place = |i: usize| {
        if i < head || a.len() == b.len() {
            Some(i)
        } else {
            (i >= a.len() - tail).then(|| i + b.len() - a.len())
        }
    };
    (0..a.len()).map(place).collect()
}

impl Draft {
    /// Belgeye yazılabilecek hali: yarım satırlar atılır.
    fn clean(&self) -> Self {
        let mut d = self.clone();
        d.rows
            .retain(|r| !matches!(r, Row::Header { name, .. } if name.trim().is_empty()));
        d.tests.retain(|t| !t.trim().is_empty());
        d.sets.retain(|(n, v)| super::is_name(n) && !v.trim().is_empty());
        d.body.truncate(d.body.trim_end().len());
        d
    }
}

impl Client {
    pub fn file(&self) -> Option<&File> {
        self.parsed.as_ref().map(|p| &p.file)
    }
    pub fn count(&self) -> usize {
        self.file().map_or(0, |f| f.requests.len())
    }
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
    /// Yanıtı beklenen istek ve gönderildiği an.
    pub fn waiting(&self) -> Option<(usize, Instant)> {
        self.running.as_ref().map(|r| (r.index, r.since))
    }
    pub fn cancel(&mut self) {
        if let Some(r) = &mut self.running {
            r.queue.clear();
            r.handle.cancel();
        }
    }
    pub fn outcome(&self) -> Option<&Outcome> {
        self.outcomes.get(self.selected)?.as_ref()
    }
    pub fn forget(&mut self) {
        self.vars.clear();
        self.jar.clear();
    }

    /// Belge değiştiyse yeniden okur; yanıtlar isteklerinin yanında kalır.
    pub fn update(&mut self, key: DocKey, s: &Snapshot) {
        if self.parsed.as_ref().is_none_or(|p| p.key != key) {
            let bytes = if s.len() <= MAX_FILE {
                s.read(0..s.len())
            } else {
                vec![]
            };
            let text = String::from_utf8(bytes).unwrap_or_default();
            let file = super::parse(&text);
            if let Some(old) = &self.parsed {
                let map = moved(old, &text, &file);
                let mut outcomes: Vec<_> = file.requests.iter().map(|_| None).collect();
                for (o, to) in std::mem::take(&mut self.outcomes).into_iter().zip(&map) {
                    if let Some(to) = to {
                        outcomes[*to] = o;
                    }
                }
                self.outcomes = outcomes;
                let place = |i: usize| map.get(i).copied().flatten();
                if let Some(r) = &mut self.running {
                    r.queue = r.queue.iter().filter_map(|i| place(*i)).collect();
                    // Silinen isteğin yanıtı hiçbir yere yazılmaz.
                    r.index = place(r.index).unwrap_or(usize::MAX);
                }
                self.selected = place(self.selected).unwrap_or(self.selected);
            }
            self.outcomes.resize_with(file.requests.len(), || None);
            self.parsed = Some(Parsed { key, text, file });
        }
        self.selected = self.selected.min(self.count().saturating_sub(1));
        if self.form != Some((key, self.selected)) {
            self.form = Some((key, self.selected));
            let i = self.selected;
            let draft = self
                .file()
                .and_then(|f| f.requests.get(i))
                .map(|r| r.draft.clone());
            self.draft = draft.unwrap_or_default();
            self.params = super::params(&self.draft.url);
        }
    }

    fn scope(&self) -> Scope {
        let env = self.envs.iter().find(|e| Some(&e.0) == self.env.as_ref());
        Scope(vec![
            self.vars.clone(),
            self.file().map(|f| f.vars.clone()).unwrap_or_default(),
            env.map(|e| e.1.clone()).unwrap_or_default(),
        ])
    }

    /// Ortam dosyalarını yeniden okur.
    pub fn read_envs(&mut self, jobs: &Jobs, dir: Option<PathBuf>) {
        let id = next_id();
        self.env_job = Some(id);
        let msg = move |done| Msg::Http(HttpMsg { id, done });
        jobs.spawn(
            move |_| msg(Done::Envs(load_envs(dir.as_deref()))),
            move || msg(Done::Crashed),
        );
    }
    pub fn knows_envs(&self) -> bool {
        self.env_job.is_some()
    }

    fn start(&mut self, mut queue: Vec<usize>, jobs: &Jobs, dir: Option<PathBuf>, temp: PathBuf) {
        self.running = None;
        if queue.is_empty() {
            return;
        }
        let index = queue.remove(0);
        let Some(draft) = self
            .file()
            .and_then(|f| f.requests.get(index))
            .map(|r| r.draft.clone())
        else {
            return;
        };
        let (id, handle) = (next_id(), Handle::default());
        let (mut scope, env, mut jar) = (self.scope(), self.env.clone(), self.jar.clone());
        self.running = Some(Running {
            id,
            index,
            queue,
            handle: handle.clone(),
            since: Instant::now(),
        });
        let work = move |_: &Jobs| {
            let envs = load_envs(dir.as_deref());
            scope.0[2] = envs
                .iter()
                .find(|e| Some(&e.0) == env.as_ref())
                .map(|e| e.1.clone())
                .unwrap_or_default();
            let result = send::prepare(&draft, &scope, dir.as_deref())
                .and_then(|o| send::send(&o, &mut jar, &temp, &handle));
            let mut sent = Sent {
                result,
                checks: vec![],
                sets: vec![],
                jar,
                envs,
                text: None,
            };
            if let Ok(r) = &sent.result {
                sent.checks = draft.tests.iter().map(|t| check::check(t, r, &scope)).collect();
                for (name, from) in &draft.sets {
                    let value = check::value(from, r);
                    sent.checks.push(Checked {
                        rule: format!("{name} = {from}"),
                        ok: value.is_some(),
                        got: None,
                        broken: false,
                    });
                    sent.sets.extend(value.map(|v| (name.clone(), v)));
                }
                if !r.is_binary() {
                    let text = r.pretty();
                    let name = r.language().filter(|_| text.len() <= MAX_COLORED);
                    let language = rp_syntax::languages().iter().find(|l| Some(l.name) == name);
                    let buffer = Buffer::from_bytes(text.into_bytes());
                    sent.text = Some((buffer, language.copied().unwrap_or(PLAIN_TEXT)));
                }
            }
            Msg::Http(HttpMsg {
                id,
                done: Done::Sent(Box::new(sent)),
            })
        };
        let done = Done::Crashed;
        jobs.spawn(work, move || Msg::Http(HttpMsg { id, done }));
    }

    fn finish(&mut self, s: Sent) {
        let index = self.running.as_ref().map(|r| r.index);
        self.jar = s.jar;
        self.envs = s.envs;
        for (name, value) in s.sets {
            self.vars.retain(|v| v.0 != name);
            self.vars.push((name, value));
        }
        if let Some(slot) = index.and_then(|i| self.outcomes.get_mut(i)) {
            *slot = Some(Outcome {
                result: s.result,
                checks: s.checks,
                shown: s.text.map(|(buffer, language)| Shown {
                    view: EditorView::default(),
                    buffer,
                    hl: Highlighter::new(language),
                }),
            });
        }
    }
}

fn eol_text(d: &Document) -> &'static str {
    match memory_eol(d.format.eol) {
        Eol::CrLf => "\r\n",
        _ => "\n",
    }
}

fn folder(d: &Document) -> Option<PathBuf> {
    d.path.as_ref()?.parent().map(Path::to_path_buf)
}

const TEMPLATE: &str = "### {0}\nGET https://\nAccept: application/json\n";

impl App {
    fn http_tab(&mut self, pane: usize) -> Option<(&mut Tab, &Document)> {
        let p = self.ws.panes.get_mut(pane)?;
        let tab = p.tabs.get_mut(p.active)?;
        let doc = self.ws.docs.get(&tab.doc)?;
        Some((tab, doc))
    }

    pub fn is_http(&self) -> bool {
        let id = self.ws.active_id();
        id.and_then(|id| self.preview_kind(id)) == Some(Kind::Http)
    }

    /// Yeni belgede boş bir istek açar.
    pub fn new_http(&mut self) {
        self.ws.new_untitled();
        self.show_active();
        let text = fill(TEMPLATE, &[self.t(T::HttpRequest)]);
        if let Some((_, d)) = self.ws.active_mut()
            && let Some(l) = rp_syntax::languages().iter().find(|l| l.name == "HTTP")
        {
            d.set_language(*l);
        }
        self.http_insert(0, &text, 0);
        self.set_preview(Mode::Preview);
        if let Some((tab, _)) = self.ws.active_mut() {
            tab.preview.http.look.focus_url = true;
        }
    }

    fn http_insert(&mut self, at: usize, text: &str, caret: usize) -> bool {
        let Some(doc) = self.ws.active_doc() else {
            return false;
        };
        let eol = eol_text(doc);
        let edit = Edit {
            range: at..at,
            insert: text.replace('\n', eol).into_bytes(),
        };
        self.apply_edits(&[edit], vec![Selection::caret(caret)])
    }

    /// Dosyanın sonuna yeni istek ekler ve onu seçer.
    pub fn add_http(&mut self, pane: usize) {
        self.ws.focused = pane;
        let Some(doc) = self.ws.active_doc() else { return };
        let s = doc.buffer.snapshot();
        let gap = match s.len() {
            0 => "",
            n if s.byte_at(n - 1) == Some(b'\n') => "\n",
            _ => "\n\n",
        };
        let text = format!("{gap}{}", fill(TEMPLATE, &[self.t(T::HttpRequest)]));
        let at = s.len();
        if !self.http_insert(at, &text, at) {
            return;
        }
        if let Some((tab, doc)) = self.http_tab(pane) {
            let c = &mut tab.preview.http;
            c.update(doc.key(), &doc.buffer.snapshot());
            c.selected = c.count().saturating_sub(1);
            c.look.focus_url = true;
            let to = c.file().and_then(|f| f.requests.last()).map(|r| r.line.start);
            if let Some(to) = to {
                tab.view.set_selections(vec![Selection::caret(to)]);
                tab.preview.followed = Some(to);
            }
        }
    }

    /// Formdaki değişikliği belgeye yazar.
    pub fn write_http(&mut self, pane: usize) {
        self.ws.focused = pane;
        let Some((tab, doc)) = self.http_tab(pane) else {
            return;
        };
        let eol = eol_text(doc);
        let c = &mut tab.preview.http;
        let Some(p) = c.parsed.as_ref().filter(|p| p.key == doc.key()) else {
            return;
        };
        let Some(r) = p.file.requests.get(c.selected) else {
            return;
        };
        let Some((range, text)) = r.rewrite(&p.text, &c.draft.clean(), eol) else {
            return;
        };
        let (at, index, count) = (r.line.start.min(range.start), c.selected, c.count());
        let edit = Edit {
            range,
            insert: text.into_bytes(),
        };
        let done = self.apply_edits(&[edit], vec![Selection::caret(at)]);
        let Some((tab, doc)) = self.http_tab(pane) else {
            return;
        };
        tab.preview.followed = Some(tab.view.primary().head);
        let c = &mut tab.preview.http;
        let kept = done.then(|| (c.draft.clone(), c.params.clone()));
        c.update(doc.key(), &doc.buffer.snapshot());
        // Yazılan metin isteği bölmediyse form olduğu gibi kalır.
        match kept {
            Some(k) if c.count() == count && c.selected == index => (c.draft, c.params) = k,
            _ => c.form = None,
        }
    }

    /// Seçili isteği ya da dosyadaki isteklerin tümünü sırayla gönderir.
    pub fn send_http(&mut self, pane: usize, all: bool) {
        let (jobs, temp) = (self.jobs.clone(), self.data_dir.join("http"));
        let Some((tab, doc)) = self.http_tab(pane) else {
            return;
        };
        if doc.loading {
            return;
        }
        let dir = folder(doc);
        let c = &mut tab.preview.http;
        c.update(doc.key(), &doc.buffer.snapshot());
        let queue = if all {
            (0..c.count()).collect()
        } else {
            vec![c.selected]
        };
        if all {
            // Baştan çalışan sıra önceki oturumun çerezine ve değişkenine dayanmasın.
            c.forget();
            c.outcomes.iter_mut().for_each(|o| *o = None);
        }
        if c.count() == 0 {
            return self.toasts.error(self.t(T::HttpNone));
        }
        c.start(queue, &jobs, dir, temp);
    }

    /// F5: imlecin bulunduğu isteği gönderir, yanıt metnin yanında açılır.
    pub fn run_http(&mut self, all: bool) {
        let pane = self.ws.focused;
        if self.preview_mode() == Mode::Edit {
            self.set_preview(Mode::Both);
        }
        if let Some((tab, doc)) = self.http_tab(pane) {
            let c = &mut tab.preview.http;
            c.update(doc.key(), &doc.buffer.snapshot());
            if tab.preview.mode == Mode::Both {
                let at = tab.view.primary().head;
                c.selected = c.file().and_then(|f| f.at(at)).unwrap_or(0);
                tab.preview.followed = Some(at);
            }
        }
        self.send_http(pane, all);
    }

    pub fn on_http(&mut self, m: HttpMsg) {
        let (jobs, temp) = (self.jobs.clone(), self.data_dir.join("http"));
        let docs = &self.ws.docs;
        for t in self.ws.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            let c = &mut t.preview.http;
            if c.env_job == Some(m.id) {
                if let Done::Envs(e) = m.done {
                    c.envs = e;
                }
                return;
            }
            if c.running.as_ref().is_none_or(|r| r.id != m.id) {
                continue;
            }
            match m.done {
                Done::Sent(s) => c.finish(*s),
                _ => {
                    c.running = None;
                    return self.toasts.error(self.lang.t(T::InternalError));
                }
            }
            let queue = c
                .running
                .as_mut()
                .map(|r| std::mem::take(&mut r.queue))
                .unwrap_or_default();
            match docs.get(&t.doc) {
                Some(d) => c.start(queue, &jobs, folder(d), temp),
                None => c.running = None,
            }
            return;
        }
    }

    /// Seçili isteği uçbirimde çalışacak `curl` komutu olarak kopyalar.
    pub fn copy_curl(&mut self, pane: usize, ctx: &Context) {
        let Some((tab, doc)) = self.http_tab(pane) else {
            return;
        };
        let (dir, c) = (folder(doc), &tab.preview.http);
        match send::prepare(&c.draft.clean(), &c.scope(), dir.as_deref()) {
            Ok(o) => {
                ctx.copy_text(o.command());
                self.toasts.info(self.lang.t(T::HttpCopied));
            }
            Err(e) => self.toasts.error(self.http_failure(&e)),
        }
    }

    pub fn http_failure(&self, f: &Failure) -> String {
        let t = |k, v: &str| fill(self.lang.t(k), &[v]);
        match f {
            Failure::NoTool => self.t(T::HttpNoTool).to_owned(),
            Failure::Cancelled => self.t(T::HttpCancelled).to_owned(),
            Failure::Address => self.t(T::HttpAddress).to_owned(),
            Failure::Variable(v) => t(T::HttpVariable, &format!("{{{{{v}}}}}")),
            Failure::Line(l) => t(T::HttpLine, l),
            Failure::File(e) => t(T::HttpFile, e),
            Failure::Certificate(e) => t(T::HttpCertificate, e),
            Failure::Network(e) => t(T::HttpNetwork, e),
        }
    }

    /// Yanıt gövdesini yeni sekmede açar.
    pub fn open_response(&mut self, pane: usize) {
        let Some((tab, _)) = self.http_tab(pane) else {
            return;
        };
        let shown = tab.preview.http.outcome().and_then(|o| o.shown.as_ref());
        let Some(shown) = shown else { return };
        let (s, language) = (shown.buffer.snapshot(), shown.hl.language());
        self.ws.focused = pane;
        self.ws.new_untitled();
        self.show_active();
        let Some((_, d)) = self.ws.active_mut() else {
            return;
        };
        d.set_language(language);
        let mut insert = s.read(0..s.len());
        if eol_text(d) == "\r\n"
            && let Ok(t) = std::str::from_utf8(&insert)
        {
            insert = t.replace("\r\n", "\n").replace('\n', "\r\n").into_bytes();
        }
        self.apply_edits(&[Edit { range: 0..0, insert }], vec![Selection::caret(0)]);
    }

    /// Yanıt odaktayken düzenleme komutları belgeye değil ona gider.
    pub fn run_in_response(&mut self, cmd: Cmd, ctx: &Context) -> bool {
        let Some(d) = self.ws.active_doc().filter(|_| self.is_http()) else {
            return false;
        };
        let mut options = self.editor_options(d);
        options.read_only = true;
        let Some((tab, _)) = self.ws.active_mut() else {
            return false;
        };
        let c = &mut tab.preview.http;
        if !c.response_focused || tab.preview.mode == Mode::Edit {
            return false;
        }
        let shown = c
            .outcomes
            .get_mut(c.selected)
            .and_then(|o| o.as_mut()?.shown.as_mut());
        let Some(s) = shown else { return false };
        match cmd {
            Cmd::Edit(
                e @ (Command::Copy
                | Command::SelectAll
                | Command::ToggleFold
                | Command::FoldAll
                | Command::UnfoldAll),
            ) => {
                s.view.exec(ctx, e, &mut s.buffer, &mut s.hl, &options);
            }
            Cmd::Edit(_) | Cmd::Op(_) | Cmd::Paste | Cmd::Complete => {}
            _ => return false,
        }
        true
    }
}
