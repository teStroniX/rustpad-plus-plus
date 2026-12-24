//! Git işaretleri: belgenin son commit'teki halinden farklı satırları.
mod blame;

use crate::app::{App, memory_eol};
use crate::compare::transfer;
use crate::documents::{DocId, DocKey, Document};
use crate::i18n::T;
use crate::jobs::Msg;
use rp_diff::Hunk;
use rp_editor::{DiffKind, DiffLayer};
use rp_text::{Edit, Encoding, FileStamp, Selection, Snapshot};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Daha büyük belge karşılaştırılmaz.
const MAX_BYTES: usize = 64 << 20;
/// Bundan büyük belge her tuşta değil, yazmaya ara verilince karşılaştırılır.
const LIVE_BYTES: usize = 1 << 20;
const PAUSE: Duration = Duration::from_millis(400);

/// Deponun geçerli commit'inin ucuz parmak izi: HEAD ve hareket kaydının damgaları.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head([Option<FileStamp>; 2]);

impl Head {
    pub fn of(git_dir: &Path) -> Self {
        Self(["HEAD", "logs/HEAD"].map(|f| FileStamp::of(&git_dir.join(f)).ok()))
    }
}

/// Dosyanın deposu ve son commit'teki hali.
pub struct Loaded {
    repo: Option<(PathBuf, Head)>,
    base: Option<Snapshot>,
}

pub enum GitMsg {
    Loaded {
        doc: DocId,
        id: u64,
        loaded: Loaded,
    },
    Marked {
        key: DocKey,
        id: u64,
        layer: Option<Arc<DiffLayer>>,
        hunks: Vec<Hunk>,
    },
    /// Satırların sahipleri; sorulamadıysa `None`.
    Blamed {
        doc: DocId,
        id: u64,
        found: Option<blame::Blamed>,
    },
    /// Bu depolarda HEAD değişti.
    Moved(Vec<PathBuf>),
}

/// Belgenin nereden okunduğu; değişirse eski hal yeniden okunur.
#[derive(Clone, PartialEq)]
struct Source {
    path: PathBuf,
    encoding: Encoding,
}

struct Tracked {
    source: Source,
    /// Son okuma ya da karşılaştırma işinin numarası.
    id: u64,
    loading: bool,
    loaded: Option<Loaded>,
    /// Karşılaştırılan son sürüm; sürüyorsa `comparing`.
    compared: Option<DocKey>,
    comparing: bool,
    layer: Option<Arc<DiffLayer>>,
    /// `compared` sürümündeki farklar: solda eski hal.
    hunks: Arc<Vec<Hunk>>,
    /// `layer`ın anlattığı satır sayısı.
    lines: usize,
    /// Bekleyen sürüm ve ilk görüldüğü an.
    pending: Option<(DocKey, Instant)>,
    blame: Option<blame::Blame>,
}

#[derive(Default)]
pub struct Git {
    docs: HashMap<DocId, Tracked>,
    next: u64,
}

#[cfg(test)]
impl Git {
    pub fn layer(&self, id: DocId) -> Option<&Arc<DiffLayer>> {
        self.docs.get(&id)?.layer.as_ref()
    }
    pub fn is_loaded(&self, id: DocId) -> bool {
        self.docs.get(&id).is_some_and(|t| t.loaded.is_some())
    }
}

pub struct Repo {
    /// Çalışma klasörünün kökü.
    pub root: PathBuf,
    pub git_dir: PathBuf,
}

/// Dosyayı kapsayan depo. Alt modül ve ek çalışma klasöründe `.git` bir dosyadır ve asıl yeri
/// gösterir.
pub fn find_repo(file: &Path) -> Option<Repo> {
    let dot = file
        .ancestors()
        .skip(1)
        .map(|d| d.join(".git"))
        .find(|d| d.exists())?;
    if dot.is_dir() {
        return Some(Repo {
            root: dot.parent()?.to_path_buf(),
            git_dir: dot,
        });
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let to = text.strip_prefix("gitdir:")?.trim();
    let root = dot.parent()?.to_path_buf();
    Some(Repo {
        git_dir: root.join(to),
        root,
    })
}

/// Konsol penceresi açmayan ve konsolda soru sormayan Git komutu.
pub fn command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).env("GIT_TERMINAL_PROMPT", "0");
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn git(dir: &Path, args: &[&str]) -> io::Result<Output> {
    command(dir).args(args).env("GIT_OPTIONAL_LOCKS", "0").output()
}

/// Depodaki bir dosya sürümü: `commit:yol`.
pub fn open_blob(dir: &Path, name: &str, encoding: Option<Encoding>) -> Option<rp_text::LoadedFile> {
    // `cat-file` depodaki ayarlardan süzgeç ya da dönüştürücü çalıştırmaz.
    let out = git(dir, &["cat-file", "blob", name]).ok()?;
    // Büyük dosya deposunda (LFS) yalnızca bir işaretçi tutulur.
    let pointer = out.stdout.starts_with(b"version https://git-lfs");
    if !out.status.success() || pointer || out.stdout.len() > MAX_BYTES {
        return None;
    }
    let stamp = FileStamp {
        len: out.stdout.len() as u64,
        modified: None,
    };
    rp_text::open_bytes(out.stdout, stamp, encoding).ok()
}

/// Dosyanın HEAD'deki hali. Git yoksa, dosya depoda değilse ya da henüz eklenmemişse `base` yoktur.
fn load(source: &Source) -> Loaded {
    let Some(repo) = find_repo(&source.path).map(|r| r.git_dir) else {
        return Loaded {
            repo: None,
            base: None,
        };
    };
    // Damga okumadan önce alınır: arada commit yapılırsa yeniden okunur.
    let head = Head::of(&repo);
    let base = || {
        let (dir, name) = (source.path.parent()?, source.path.file_name()?.to_str()?);
        let file = open_blob(dir, &format!("HEAD:./{name}"), Some(source.encoding))?;
        Some(file.buffer.snapshot())
    };
    let base = base();
    Loaded {
        repo: Some((repo, head)),
        base,
    }
}

/// Değişen satırlar. Silinen satırlar, yerlerinden sonraki satıra işaretlenir.
fn layer(base: &Snapshot, now: &Snapshot) -> (DiffLayer, Vec<Hunk>) {
    let c = rp_diff::compare(base, now, rp_diff::Options::default());
    let last = now.line_count() - 1;
    let mut d = DiffLayer::default();
    for h in &c.hunks {
        if h.right.is_empty() {
            let at = h.right.start.min(last);
            d.mark(at..at + 1, DiffKind::Removed);
        } else if h.left.is_empty() {
            d.mark(h.right.clone(), DiffKind::Added);
        } else {
            d.mark(h.right.clone(), DiffKind::Changed);
        }
    }
    (d, c.hunks)
}

/// Farkın kenarda işaretlendiği satırlar.
pub fn marked(h: &Hunk, now: &Snapshot) -> std::ops::Range<usize> {
    if h.right.is_empty() {
        let at = h.right.start.min(now.line_count() - 1);
        at..at + 1
    } else {
        h.right.clone()
    }
}

/// Açık değişiklik penceresi.
pub struct Peek {
    pub key: DocKey,
    /// Farkın sırası.
    pub at: usize,
    /// Pencerenin son yeri; satır görünmüyorsa orada kalır.
    pub pos: Option<egui::Pos2>,
    /// Bu karede açıldı; açan tıklama onu kapatmaz.
    pub fresh: bool,
}

fn source_of(d: &Document) -> Option<Source> {
    let plain = d.opened && !d.loading && !d.locked && d.secret.is_none() && !d.follow;
    let path = d.path.clone().filter(|_| plain && d.stamp.is_some())?;
    Some(Source {
        path,
        encoding: d.format.encoding,
    })
}

impl App {
    /// Görünen belgelerin işaretlerini güncel tutar ve görünümlere verir.
    pub fn sync_git(&mut self) {
        self.git.docs.retain(|id, _| self.ws.docs.contains_key(id));
        let on = self.settings.git_marks && !self.is_comparing();
        if !self.settings.git_marks {
            self.git.docs.clear();
        }
        for i in 0..self.ws.panes.len() {
            let p = &self.ws.panes[i];
            let Some(id) = p.tabs.get(p.active).map(|t| t.doc) else {
                continue;
            };
            let layer = if on { self.git_layer(id, i) } else { None };
            let p = &mut self.ws.panes[i];
            if let Some(t) = p.tabs.get_mut(p.active) {
                t.view.set_changes(layer);
            }
        }
        let heads = self
            .git
            .docs
            .values()
            .filter_map(|t| t.loaded.as_ref()?.repo.clone());
        let mut heads: Vec<_> = heads.collect();
        heads.sort_by(|a, b| a.0.cmp(&b.0));
        heads.dedup();
        self.watcher.watch_heads(heads);
        self.sync_blame();
    }

    fn git_layer(&mut self, id: DocId, pane: usize) -> Option<Arc<DiffLayer>> {
        let d = self.ws.docs.get(&id)?;
        let Some(source) = source_of(d) else {
            // Yeniden yüklenirken eski işaretler durur.
            return self.git.docs.get(&id).filter(|_| d.loading)?.layer.clone();
        };
        if self.git.docs.get(&id).is_none_or(|t| t.source != source) {
            self.git.next += 1;
            let new = Tracked {
                source: source.clone(),
                id: self.git.next,
                loading: true,
                loaded: None,
                compared: None,
                comparing: false,
                layer: None,
                hunks: Arc::default(),
                lines: 0,
                pending: None,
                blame: None,
            };
            self.start_git_load(id, new.id, source);
            self.git.docs.insert(id, new);
            return None;
        }
        let t = self.git.docs.get_mut(&id)?;
        let (key, s) = (d.key(), d.buffer.snapshot());
        let base = t.loaded.as_ref()?.base.clone();
        let Some(base) = base.filter(|_| s.len() <= MAX_BYTES) else {
            t.layer = None;
            return None;
        };
        if !s.index_ready() || !base.index_ready() {
            return t.layer.clone();
        }
        // Yeni sonuç gelene dek işaretler eklenen ve silinen satırlarla birlikte kayar.
        let delta = s.line_count() as isize - t.lines as isize;
        if let Some(l) = t.layer.as_mut().filter(|_| delta != 0) {
            let p = &self.ws.panes[pane];
            let caret = s.line_of(p.tabs[p.active].view.primary().head);
            Arc::make_mut(l).shift(caret.saturating_sub(delta.max(0) as usize), delta);
            t.lines = s.line_count();
        }
        // Son commit yeniden okunurken başlayan karşılaştırma, okunanın numarasını ezip onu düşürürdü.
        if t.compared == Some(key) || t.comparing || t.loading {
            return t.layer.clone();
        }
        if t.compared.is_some() && s.len() > LIVE_BYTES {
            let since = match t.pending {
                Some((k, at)) if k == key => at,
                _ => t.pending.insert((key, Instant::now())).1,
            };
            if let Some(wait) = PAUSE.checked_sub(since.elapsed()) {
                self.jobs.context().request_repaint_after(wait);
                return t.layer.clone();
            }
        }
        (t.pending, t.comparing) = (None, true);
        self.git.next += 1;
        t.id = self.git.next;
        let job = t.id;
        self.jobs.spawn(
            move |_| {
                let (layer, hunks) = layer(&base, &s);
                Msg::Git(GitMsg::Marked {
                    key,
                    id: job,
                    layer: Some(Arc::new(layer)),
                    hunks,
                })
            },
            move || {
                Msg::Git(GitMsg::Marked {
                    key,
                    id: job,
                    layer: None,
                    hunks: vec![],
                })
            },
        );
        t.layer.clone()
    }

    fn start_git_load(&self, doc: DocId, id: u64, source: Source) {
        let none = || Loaded {
            repo: None,
            base: None,
        };
        self.jobs.spawn(
            move |_| {
                let loaded = load(&source);
                Msg::Git(GitMsg::Loaded { doc, id, loaded })
            },
            move || {
                let loaded = none();
                Msg::Git(GitMsg::Loaded { doc, id, loaded })
            },
        );
    }

    pub fn on_git(&mut self, m: GitMsg) {
        match m {
            GitMsg::Loaded { doc, id, loaded } => {
                if let Some(t) = self.git.docs.get_mut(&doc).filter(|t| t.loading && t.id == id) {
                    (t.loading, t.loaded) = (false, Some(loaded));
                    (t.compared, t.comparing) = (None, false);
                    t.blame = None;
                }
            }
            GitMsg::Marked {
                key,
                id,
                layer,
                hunks,
            } => {
                let lines = self
                    .ws
                    .docs
                    .get(&key.id)
                    .map_or(0, |d| d.buffer.snapshot().line_count());
                let same = self.ws.docs.get(&key.id).is_some_and(|d| d.key() == key);
                if let Some(t) = self
                    .git
                    .docs
                    .get_mut(&key.id)
                    .filter(|t| t.comparing && t.id == id)
                {
                    (t.compared, t.comparing) = (Some(key), false);
                    // Bu arada yazıldıysa hemen yenisi hesaplanır; kaymış eski işaretler o ana dek durur.
                    if same {
                        (t.layer, t.lines) = (layer, lines);
                        t.hunks = Arc::new(hunks);
                    }
                }
            }
            GitMsg::Blamed { doc, id, found } => self.on_blamed(doc, id, found),
            GitMsg::Moved(repos) => {
                self.scm.refresh();
                let mut again = vec![];
                for (doc, t) in &mut self.git.docs {
                    let repo = t.loaded.as_ref().and_then(|l| l.repo.as_ref());
                    if !t.loading && repo.is_some_and(|r| repos.contains(&r.0)) {
                        self.git.next += 1;
                        (t.id, t.loading) = (self.git.next, true);
                        again.push((*doc, t.id, t.source.clone()));
                    }
                }
                for (doc, id, source) in again {
                    self.start_git_load(doc, id, source);
                }
            }
        }
    }

    fn git_marks(&self) -> Option<&Arc<DiffLayer>> {
        let t = self.git.docs.get(&self.ws.active_id()?)?;
        t.layer.as_ref().filter(|_| !self.is_comparing())
    }
    pub fn has_git_marks(&self) -> bool {
        self.git_marks().is_some_and(|l| l.marks().next().is_some())
    }

    /// Son commit'ten beri değişen sonraki (önceki) bölüme gider; uçta başa döner.
    pub fn go_to_change(&mut self, forward: bool) {
        let Some(l) = self.git_marks().cloned() else {
            return;
        };
        let Some((tab, d)) = self.ws.active_mut() else {
            return;
        };
        let at = d.buffer.snapshot().line_of(tab.view.primary().head);
        let starts = || l.marks().map(|m| m.0.start);
        let to = if forward {
            starts().find(|s| *s > at).or_else(|| starts().next())
        } else {
            starts()
                .take_while(|s| *s < at)
                .last()
                .or_else(|| starts().last())
        };
        if let Some(line) = to {
            tab.view.go_to_line(&d.buffer, line);
            self.focus_editor = true;
        }
    }

    /// Görünen metne ait farklar ve metinler (eski, yeni). Sonuç henüz eskiyse `None`.
    pub fn git_hunks(&self) -> Option<(Arc<Vec<Hunk>>, [Snapshot; 2])> {
        self.git_marks()?;
        let d = self.ws.active_doc()?;
        let t = self.git.docs.get(&d.id)?;
        let base = t.loaded.as_ref()?.base.clone()?;
        (t.compared == Some(d.key())).then(|| (t.hunks.clone(), [base, d.buffer.snapshot()]))
    }

    /// Satırdaki değişikliği gösterir.
    pub fn open_change(&mut self, line: usize) {
        let Some((hunks, [_, now])) = self.git_hunks() else {
            return self.toasts.info(self.t(T::Comparing));
        };
        let Some(d) = self.ws.active_doc() else { return };
        match hunks.iter().position(|h| marked(h, &now).contains(&line)) {
            Some(at) => {
                self.peek = Some(Peek {
                    key: d.key(),
                    at,
                    pos: None,
                    fresh: true,
                });
            }
            None => self.toasts.info(self.t(T::NoDiffHere)),
        }
    }

    pub fn show_change(&mut self) {
        self.open_change(self.caret_line());
    }

    /// Penceredeki değişiklikten sonrakine (öncekine) geçer.
    pub fn step_change(&mut self, forward: bool) {
        let Some((hunks, [_, now])) = self.git_hunks() else {
            return;
        };
        let Some(p) = self.peek.as_mut().filter(|_| !hunks.is_empty()) else {
            return;
        };
        let n = hunks.len();
        p.at = (p.at + if forward { 1 } else { n - 1 }) % n;
        let line = marked(&hunks[p.at], &now).start;
        if let Some((tab, d)) = self.ws.active_mut() {
            tab.view.go_to_line(&d.buffer, line);
        }
    }

    /// Seçimin değdiği değişiklikleri, seçim yoksa imleçtekini son commit'teki haline döndürür.
    pub fn revert_change(&mut self) {
        let Some((hunks, [_, now])) = self.git_hunks() else {
            return self.toasts.info(self.t(T::Comparing));
        };
        let Some(tab) = self.ws.active_tab() else { return };
        let r = tab.view.primary().range();
        // Satır başında biten seçim o satırı kapsamaz.
        let last = if r.is_empty() { r.end } else { r.end - 1 };
        let lines = now.line_of(r.start)..now.line_of(last) + 1;
        let touched = |h: &Hunk| {
            let m = marked(h, &now);
            m.start < lines.end && lines.start < m.end
        };
        let chosen: Vec<_> = (0..hunks.len()).filter(|&i| touched(&hunks[i])).collect();
        if chosen.is_empty() {
            return self.toasts.info(self.t(T::NoDiffHere));
        }
        self.revert_hunks(&chosen);
    }

    pub fn revert_hunks(&mut self, chosen: &[usize]) {
        if self.refuse_edit() {
            return;
        }
        let (Some((hunks, texts)), Some(d)) = (self.git_hunks(), self.ws.active_doc()) else {
            return;
        };
        let eol = match memory_eol(d.format.eol) {
            rp_text::Eol::CrLf => &b"\r\n"[..],
            _ => b"\n",
        };
        let edits = chosen.iter().map(|&i| transfer::edit(&texts, &hunks[i], 1, eol));
        let edits: Vec<(Edit, usize)> = edits.collect();
        let Some((first, skip)) = edits.first() else {
            return;
        };
        let caret = Selection::caret(first.range.start + skip);
        let edits: Vec<_> = edits.into_iter().map(|e| e.0).collect();
        self.apply_edits(&edits, vec![caret]);
        self.focus_editor = true;
    }

    pub fn has_commit_text(&self) -> bool {
        let t = self.ws.active_id().and_then(|id| self.git.docs.get(&id));
        let base = t.and_then(|t| t.loaded.as_ref()?.base.as_ref());
        base.is_some() && !self.is_comparing()
    }

    /// Belgenin son commit'teki halini solda açar ve karşılaştırır.
    pub fn compare_with_commit(&mut self) {
        if !self.has_commit_text() {
            return;
        }
        let Some(d) = self.ws.active_doc() else { return };
        let base = self
            .git
            .docs
            .get(&d.id)
            .and_then(|t| t.loaded.as_ref()?.base.clone());
        let Some(base) = base else { return };
        let mut old = Document::new(0);
        old.buffer = rp_text::Buffer::from_bytes(base.read(0..base.len()));
        (old.format, old.saved_format) = (d.format, d.format);
        old.set_language(d.hl.language());
        old.base_of = Some(crate::documents::OldVersion {
            name: self.doc_name(d),
            commit: None,
        });
        let id = d.id;
        let old = self.ws.add(old);
        self.start_compare(old, id);
        // Düzenlenebilen taraf odakta kalır.
        self.ws.focused = 1;
        self.show_active();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    #[test]
    fn lines_are_marked_by_what_happened_to_them() {
        let snap = |t: &str| Buffer::from_bytes(t.into()).snapshot();
        let marks = |a, b| layer(&snap(a), &snap(b)).0.marks().cloned().collect::<Vec<_>>();
        use DiffKind::*;
        assert_eq!(
            marks("a\nb\nc\nd\ne\n", "a\nB\nc\ne\nyeni\n"),
            [(1..2, Changed), (3..4, Removed), (4..5, Added),]
        );
        // Belgenin sonu silinince son satır işaretlenir; satır sonu türü fark değildir.
        assert_eq!(marks("a\nb", "a"), [(0..1, Removed)]);
        assert_eq!(marks("a\r\nb\r\n", "a\nb\n"), []);
    }
}
