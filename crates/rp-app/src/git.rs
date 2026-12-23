//! Git işaretleri: belgenin son commit'teki halinden farklı satırları.
use crate::app::App;
use crate::documents::{DocId, DocKey, Document};
use crate::jobs::Msg;
use rp_editor::{DiffKind, DiffLayer};
use rp_text::{Encoding, FileStamp, Snapshot};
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
    /// `layer`ın anlattığı satır sayısı.
    lines: usize,
    /// Bekleyen sürüm ve ilk görüldüğü an.
    pending: Option<(DocKey, Instant)>,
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

/// Dosyayı kapsayan çalışma klasörünün `.git` klasörü. Alt modül ve ek çalışma klasöründe
/// `.git` bir dosyadır ve asıl yeri gösterir.
fn git_dir(file: &Path) -> Option<PathBuf> {
    let dot = file
        .ancestors()
        .skip(1)
        .map(|d| d.join(".git"))
        .find(|d| d.exists())?;
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let to = text.strip_prefix("gitdir:")?.trim();
    Some(dot.parent()?.join(to))
}

/// Git'i konsol penceresi açmadan çalıştırır.
fn git(dir: &Path, args: &[&str]) -> io::Result<Output> {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args);
    c.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c.output()
}

/// Dosyanın HEAD'deki hali. Git yoksa, dosya depoda değilse ya da henüz eklenmemişse `base` yoktur.
fn load(source: &Source) -> Loaded {
    let Some(repo) = git_dir(&source.path) else {
        return Loaded {
            repo: None,
            base: None,
        };
    };
    // Damga okumadan önce alınır: arada commit yapılırsa yeniden okunur.
    let head = Head::of(&repo);
    let base = || {
        let (dir, name) = (source.path.parent()?, source.path.file_name()?.to_str()?);
        // `cat-file` depodaki ayarlardan süzgeç ya da dönüştürücü çalıştırmaz.
        let out = git(dir, &["cat-file", "blob", &format!("HEAD:./{name}")]).ok()?;
        // Büyük dosya deposunda (LFS) yalnızca bir işaretçi tutulur.
        let pointer = out.stdout.starts_with(b"version https://git-lfs");
        if !out.status.success() || pointer || out.stdout.len() > MAX_BYTES {
            return None;
        }
        let stamp = FileStamp {
            len: out.stdout.len() as u64,
            modified: None,
        };
        let file = rp_text::open_bytes(out.stdout, stamp, Some(source.encoding)).ok()?;
        Some(file.buffer.snapshot())
    };
    let base = base();
    Loaded {
        repo: Some((repo, head)),
        base,
    }
}

/// Değişen satırlar. Silinen satırlar, yerlerinden sonraki satıra işaretlenir.
fn layer(base: &Snapshot, now: &Snapshot) -> DiffLayer {
    let c = rp_diff::compare(base, now, rp_diff::Options::default());
    let last = now.line_count() - 1;
    let mut d = DiffLayer::default();
    for h in c.hunks {
        if h.right.is_empty() {
            let at = h.right.start.min(last);
            d.mark(at..at + 1, DiffKind::Removed);
        } else if h.left.is_empty() {
            d.mark(h.right, DiffKind::Added);
        } else {
            d.mark(h.right, DiffKind::Changed);
        }
    }
    d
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
                lines: 0,
                pending: None,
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
        if t.compared == Some(key) || t.comparing {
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
                let layer = Some(Arc::new(layer(&base, &s)));
                Msg::Git(GitMsg::Marked { key, id: job, layer })
            },
            move || {
                Msg::Git(GitMsg::Marked {
                    key,
                    id: job,
                    layer: None,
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
                }
            }
            GitMsg::Marked { key, id, layer } => {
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
                    }
                }
            }
            GitMsg::Moved(repos) => {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    #[test]
    fn lines_are_marked_by_what_happened_to_them() {
        let snap = |t: &str| Buffer::from_bytes(t.into()).snapshot();
        let marks = |a, b| layer(&snap(a), &snap(b)).marks().cloned().collect::<Vec<_>>();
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
