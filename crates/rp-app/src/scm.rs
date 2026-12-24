//! Git paneli: deponun durumu ve commit, gönderme, alma gibi işlemler. Komutları kullanıcının
//! kurduğu Git çalıştırır; oturumu, anahtarları ve kancaları olduğu gibi geçerlidir.
use crate::app::App;
use crate::documents::{DocId, Document};
use crate::files::DiskChange;
use crate::git::{Head, command, find_repo};
use crate::history::HistoryMsg;
use crate::i18n::{T, fill};
use crate::jobs::Msg;
use crate::pick::{Item, Pick, PickAction, PickKind};
use crate::settings::SidebarView;
use rp_text::FileStamp;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Panel açıkken durumun yeniden okunma aralığı; büyük depoda okuma süresine göre uzar.
const POLL: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Conflict,
    Staged,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Deponun köküne göre, `/` ile ayrılmış yol.
    pub path: String,
    /// Yeniden adlandırıldıysa eski yolu.
    pub from: Option<String>,
    pub area: Area,
    /// `M`, `A`, `D`, `R`…; Git'in izlemediği dosyada `U`, çakışmada `!`.
    pub sign: char,
}

/// Yarıda duran işlem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ongoing {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl Ongoing {
    fn of(git_dir: &Path) -> Option<Self> {
        let has = |f: &str| git_dir.join(f).exists();
        if has("rebase-merge") || has("rebase-apply") {
            Some(Self::Rebase)
        } else if has("MERGE_HEAD") {
            Some(Self::Merge)
        } else if has("CHERRY_PICK_HEAD") {
            Some(Self::CherryPick)
        } else if has("REVERT_HEAD") {
            Some(Self::Revert)
        } else {
            None
        }
    }
    fn verb(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Dal yoksa (ayrık HEAD) `None`.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    /// Henüz commit yok.
    pub initial: bool,
    pub entries: Vec<Entry>,
    pub ongoing: Option<Ongoing>,
}

impl Status {
    pub fn count(&self, area: Area) -> usize {
        self.entries.iter().filter(|e| e.area == area).count()
    }
    pub fn paths(&self, area: Area) -> Vec<String> {
        let all = self.entries.iter().filter(|e| e.area == area);
        all.flat_map(Entry::paths).collect()
    }
}

impl Entry {
    /// Git'e verilecek yollar; yeniden adlandırmada eski yol da gerekir.
    pub fn paths(&self) -> impl Iterator<Item = String> + use<> {
        std::iter::once(self.path.clone()).chain(self.from.clone())
    }
    /// İçinde başka bir depo bulunan klasör.
    pub fn is_dir(&self) -> bool {
        self.path.ends_with('/')
    }
}

/// `git status --porcelain=v2 -z --branch` çıktısı.
fn parse(out: &[u8]) -> Status {
    let mut s = Status::default();
    let mut parts = out.split(|b| *b == 0).map(String::from_utf8_lossy);
    while let Some(line) = parts.next() {
        let (kind, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let mut add = |area, sign, path: &str, from| {
            s.entries.push(Entry {
                path: path.to_owned(),
                from,
                area,
                sign,
            });
        };
        match kind {
            "#" => {
                let (key, v) = rest.split_once(' ').unwrap_or((rest, ""));
                match key {
                    "branch.oid" => s.initial = v == "(initial)",
                    "branch.head" => s.branch = (v != "(detached)").then(|| v.to_owned()),
                    "branch.upstream" => s.upstream = Some(v.to_owned()),
                    "branch.ab" => {
                        let mut n = v.split(' ').map(|n| n[1..].parse().unwrap_or(0));
                        (s.ahead, s.behind) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
                    }
                    _ => {}
                }
            }
            "1" | "2" => {
                // Yoldan önceki alan sayısı; yolda boşluk olabilir.
                let fields = if kind == "1" { 8 } else { 9 };
                let Some(path) = rest.splitn(fields, ' ').nth(fields - 1) else {
                    continue;
                };
                let from = (kind == "2").then(|| parts.next().unwrap_or_default().into_owned());
                let mut xy = rest.chars();
                for area in [Area::Staged, Area::Changed] {
                    match xy.next() {
                        None | Some('.') => {}
                        Some(sign) => {
                            let from = from.clone().filter(|_| matches!(sign, 'R' | 'C'));
                            add(area, sign, path, from);
                        }
                    }
                }
            }
            "u" => {
                if let Some(path) = rest.splitn(10, ' ').nth(9) {
                    add(Area::Conflict, '!', path, None);
                }
            }
            "?" => add(Area::Changed, 'U', rest, None),
            _ => {}
        }
    }
    s
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Git kurulu değil.
    Missing,
    /// Kullanıcı durdurdu.
    Cancelled,
    NoUpstream,
    NoRemote,
    /// Uzakta bu dalda olmayan commit'ler var.
    Rejected,
    /// İşlem çakışmayla durdu.
    Conflicts,
    /// Dosyada çakışma işaretleri duruyor.
    Markers(String),
    /// Git'in kendi iletisi.
    Git(String),
    Panic,
}

pub type Cancel = Arc<AtomicBool>;

/// Depoda çalıştırılan Git komutları.
pub struct Runner<'a> {
    pub root: &'a Path,
    pub cancel: Option<&'a Cancel>,
}

/// Akışı ayrı iş parçacığında okur; Git'in arkada bıraktığı süreç akışı açık tutarsa beklenmez.
fn drain(mut from: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    let (text, (tx, rx)) = (Arc::new(Mutex::new(vec![])), channel::<()>());
    let to = text.clone();
    std::thread::spawn(move || {
        // Kanal, okuma bitince kapanır.
        let _tx = tx;
        let mut buf = vec![0; 64 << 10];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            to.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });
    (text, rx)
}

impl Runner<'_> {
    fn run(&self, args: &[&str]) -> Result<String, Fail> {
        let out = self.exec(args, None, false)?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    /// Yolları komut satırına sığmasa da verir; `*` gibi imler ad sayılır.
    fn with_paths(&self, args: &[&str], paths: &[String]) -> Result<(), Fail> {
        if paths.is_empty() {
            return Ok(());
        }
        let args = [args, &["--pathspec-from-file=-", "--pathspec-file-nul"]].concat();
        self.exec(&args, Some(paths.join("\0").into_bytes()), true)?;
        Ok(())
    }

    pub fn exec(&self, args: &[&str], input: Option<Vec<u8>>, literal: bool) -> Result<Vec<u8>, Fail> {
        let mut c = command(self.root);
        // İletiler tanınabilsin; düzenleyici açılıp beklenmesin.
        c.args(args).env("LANGUAGE", "en");
        c.env("GIT_EDITOR", "true").env("GIT_MERGE_AUTOEDIT", "no");
        if args.contains(&"status") {
            c.env("GIT_OPTIONAL_LOCKS", "0");
        }
        if literal {
            c.env("GIT_LITERAL_PATHSPECS", "1");
        }
        if input.is_some() {
            c.stdin(Stdio::piped());
        }
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| match e.kind() {
            ErrorKind::NotFound => Fail::Missing,
            _ => Fail::Git(e.to_string()),
        })?;
        if let (Some(text), Some(mut to)) = (input, child.stdin.take()) {
            std::thread::spawn(move || to.write_all(&text));
        }
        let (out, out_end) = drain(child.stdout.take().unwrap());
        let (err, err_end) = drain(child.stderr.take().unwrap());
        let mut nap = Duration::from_millis(2);
        let status = loop {
            if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Fail::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => std::thread::sleep(nap),
                Err(e) => return Err(Fail::Git(e.to_string())),
            }
            nap = (nap * 2).min(Duration::from_millis(30));
        };
        for end in [out_end, err_end] {
            // Arkada kalan bir süreç akışı açık tutuyorsa okunanla yetinilir.
            let _ = end.recv_timeout(Duration::from_secs(5));
        }
        let take = |t: Arc<Mutex<Vec<u8>>>| std::mem::take(&mut *t.lock().unwrap());
        let out = take(out);
        if status.success() {
            return Ok(out);
        }
        let mut text = String::from_utf8_lossy(&take(err)).trim().to_owned();
        if text.contains("[rejected]") {
            return Err(Fail::Rejected);
        }
        // `commit` gibi komutlar nedeni olağan çıktıya yazar.
        if text.is_empty() {
            text = String::from_utf8_lossy(&out).trim().to_owned();
        }
        if text.is_empty() {
            text = format!("git {}: {status}", args.join(" "));
        }
        Err(Fail::Git(text))
    }

    /// Durumu okur. `trusted` değilse deponun kendi ayarındaki programlar çalıştırılmaz: panel
    /// açıkken indirilmiş bir klasördeki dosyayı açmak başkasının komutunu başlatmasın.
    fn status(&self, trusted: bool) -> Result<Status, Fail> {
        let mut args: Vec<String> = vec![];
        if !trusted {
            args.extend(["-c".into(), "core.fsmonitor=".into()]);
            let list = self.exec(&["config", "--show-scope", "-z", "--list"], None, false);
            let list = list.unwrap_or_default();
            let mut parts = list.split(|b| *b == 0).map(String::from_utf8_lossy);
            while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
                let key = entry.split('\n').next().unwrap_or_default();
                let Some((filter, last)) = key.rsplit_once('.') else {
                    continue;
                };
                let runs = filter.starts_with("filter.") && matches!(last, "clean" | "process");
                if !runs || !matches!(&*scope, "local" | "worktree") {
                    continue;
                }
                if key.contains('=') {
                    return Err(Fail::Git(key.to_owned()));
                }
                for set in [format!("{key}="), format!("{filter}.required=false")] {
                    args.extend(["-c".into(), set]);
                }
            }
        }
        let fixed = "status --porcelain=v2 -z --branch --untracked-files=all --ignore-submodules=dirty";
        args.extend(fixed.split(' ').map(str::to_owned));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut s = parse(&self.exec(&args, None, false)?);
        // Git izlenmeyen dosyaları sona koyar.
        s.entries.sort_by_cached_key(|e| e.path.to_lowercase());
        Ok(s)
    }

    /// Dalın izlediği uzak dalın tam adı.
    fn upstream(&self) -> Result<String, Fail> {
        let r = self.run(&["rev-parse", "--symbolic-full-name", "@{u}"]);
        r.map_err(|e| match e {
            Fail::Git(_) => Fail::NoUpstream,
            e => e,
        })
    }

    pub fn head(&self) -> String {
        self.run(&["rev-parse", "-q", "--verify", "HEAD"])
            .unwrap_or_default()
    }

    fn push(&self) -> Result<Note, Fail> {
        match self.upstream() {
            Ok(_) => self.run(&["push", "-q"])?,
            Err(Fail::NoUpstream) => {
                let remotes = self.run(&["remote"])?;
                let origin = remotes.lines().find(|r| *r == "origin");
                let to = origin.or_else(|| remotes.lines().next()).ok_or(Fail::NoRemote)?;
                self.run(&["push", "-q", "-u", to, "HEAD"])?
            }
            Err(e) => return Err(e),
        };
        Ok(Note::Pushed)
    }

    /// Önce indirir (durdurulabilir), sonra indirileni birleştirir (yarıda kesilmez).
    fn pull(&self, git_dir: &Path) -> Result<Note, Fail> {
        let from = self.upstream()?;
        self.run(&["fetch", "-q"])?;
        let local = Runner {
            root: self.root,
            cancel: None,
        };
        let before = local.head();
        let mut args = vec!["pull", "-q"];
        // Birleştirme ya da yeniden dizme seçilmemişse Git birleştirir; seçilmişse ona uyulur.
        let chosen = local.run(&[
            "config",
            "--get-regexp",
            r"^(pull\.(rebase|ff)|branch\..*\.rebase)$",
        ]);
        if chosen.is_err() {
            args.push("--no-rebase");
        }
        args.extend([".", &from]);
        local.run(&args).map_err(|e| match Ongoing::of(git_dir) {
            Some(_) => Fail::Conflicts,
            None => e,
        })?;
        Ok(if local.head() == before {
            Note::UpToDate
        } else {
            Note::Pulled
        })
    }
}

/// Yapılacak işlem.
#[derive(Clone, Debug)]
pub enum Act {
    Stage(Vec<String>),
    /// Çakışması giderilen dosyalar.
    Resolve(Vec<String>),
    Unstage(Vec<String>),
    /// Hazırlanmamış değişiklikleri atar; izlenmeyen dosyaları siler.
    Discard {
        tracked: Vec<String>,
        untracked: Vec<String>,
    },
    /// Çakışan dosyada bir tarafı seçer.
    Take {
        path: String,
        theirs: bool,
    },
    /// `all`: önce bütün değişiklikleri hazırlar.
    Commit {
        message: String,
        all: bool,
        push: bool,
    },
    Fetch,
    Pull,
    Push,
    Switch(String),
    /// Uzak daldan yerel dal açıp ona geçer.
    Track(String),
    Create(String),
    Stash,
    StashPop,
    /// Son commit'i geri alır; değişiklikleri hazırlanmış olarak kalır.
    Undo,
    Abort(Ongoing),
    Continue(Ongoing),
    Init,
}

impl Act {
    /// Sürerken gösterilen yazı.
    fn label(&self) -> T {
        match self {
            Self::Push => T::GitPushing,
            Self::Pull => T::GitPulling,
            Self::Fetch => T::GitFetching,
            Self::Commit { push: true, .. } => T::GitPushing,
            _ => T::Working,
        }
    }
    fn network(&self) -> bool {
        matches!(self, Self::Push | Self::Pull | Self::Fetch)
    }
}

/// Biten işlemin bildirimi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    None,
    Committed,
    Pushed,
    Pulled,
    UpToDate,
    Fetched,
    Stashed,
    /// Commit yapıldı ama gönderilemedi.
    OnlyCommitted,
}

pub struct Done {
    note: Note,
    /// Geri alınan commit'in iletisi.
    message: Option<String>,
    /// Not ile birlikte gösterilecek hata.
    then: Option<Fail>,
}

impl From<Note> for Done {
    fn from(note: Note) -> Self {
        Self {
            note,
            message: None,
            then: None,
        }
    }
}

fn has_markers(file: &Path) -> bool {
    let text = std::fs::read(file).unwrap_or_default();
    let mut lines = text.split(|b| *b == b'\n');
    lines.any(|l| l.starts_with(b"<<<<<<< ") || l.starts_with(b">>>>>>> "))
}

fn perform(root: &Path, act: Act, cancel: &Cancel) -> Result<Done, Fail> {
    let g = Runner { root, cancel: None };
    let net = Runner {
        root,
        cancel: Some(cancel),
    };
    let git_dir = || find_repo(&root.join("x")).map_or_else(|| root.join(".git"), |r| r.git_dir);
    match act {
        Act::Stage(paths) => g.with_paths(&["add", "-A"], &paths)?,
        Act::Resolve(paths) => {
            if let Some(p) = paths.iter().find(|p| has_markers(&root.join(p))) {
                return Err(Fail::Markers(p.clone()));
            }
            g.with_paths(&["add", "-A"], &paths)?;
        }
        Act::Unstage(paths) if g.head().is_empty() => {
            g.with_paths(&["rm", "-q", "-r", "-f", "--cached"], &paths)?;
        }
        Act::Unstage(paths) => g.with_paths(&["reset", "-q"], &paths)?,
        Act::Discard { tracked, untracked } => {
            g.with_paths(&["checkout", "-q"], &tracked)?;
            for p in untracked {
                std::fs::remove_file(root.join(&p)).map_err(|e| Fail::Git(format!("{p}: {e}")))?;
            }
        }
        Act::Take { path, theirs } => {
            let side = if theirs { "--theirs" } else { "--ours" };
            let paths = [path];
            g.with_paths(&["checkout", "-q", side], &paths)?;
            g.with_paths(&["add", "-A"], &paths)?;
        }
        Act::Commit { message, all, push } => {
            if all {
                g.run(&["add", "-A"])?;
            }
            g.exec(&["commit", "-q", "-F", "-"], Some(message.into_bytes()), false)?;
            if push {
                // Commit yapıldı; gönderme hatası onu geri almaz.
                return Ok(match net.push() {
                    Ok(n) => n.into(),
                    Err(e) => Done {
                        then: Some(e),
                        ..Note::OnlyCommitted.into()
                    },
                });
            }
            return Ok(Note::Committed.into());
        }
        Act::Fetch => {
            net.run(&["fetch", "-q"])?;
            return Ok(Note::Fetched.into());
        }
        Act::Pull => return net.pull(&git_dir()).map(Done::from),
        Act::Push => return net.push().map(Done::from),
        Act::Switch(name) => drop(g.run(&["switch", "-q", &name])?),
        Act::Track(name) => drop(g.run(&["switch", "-q", "--track", &name])?),
        Act::Create(name) => drop(g.run(&["switch", "-q", "-c", &name])?),
        Act::Stash => {
            g.run(&["stash", "push", "-q", "-u"])?;
            return Ok(Note::Stashed.into());
        }
        Act::StashPop => drop(g.run(&["stash", "pop", "-q"])?),
        Act::Undo => {
            let message = g.run(&["log", "-1", "--format=%B"])?;
            g.run(&["reset", "-q", "--soft", "HEAD~1"])?;
            return Ok(Done {
                message: Some(message),
                ..Note::None.into()
            });
        }
        Act::Abort(o) => drop(g.run(&[o.verb(), "--abort"])?),
        Act::Continue(o) => {
            g.run(&[o.verb(), "--continue"])
                .map_err(|e| match g.run(&["ls-files", "-u"]) {
                    Ok(left) if !left.is_empty() => Fail::Conflicts,
                    _ => e,
                })?;
        }
        Act::Init => drop(g.run(&["init", "-q"])?),
    }
    Ok(Note::None.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
}

/// Yerel dallar ve henüz yerelde olmayan uzak dallar; en son kullanılan önce.
fn branches(root: &Path) -> Result<Vec<Branch>, Fail> {
    let g = Runner { root, cancel: None };
    let list = g.run(&[
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%09%(symref)",
        "refs/heads",
        "refs/remotes",
    ])?;
    let (mut local, mut remote) = (vec![], vec![]);
    for line in list.lines() {
        // `origin/HEAD` başka bir dalın takma adıdır.
        let (name, "") = line.split_once('\t').unwrap_or((line, "")) else {
            continue;
        };
        if let Some(n) = name.strip_prefix("refs/heads/") {
            local.push(n.to_owned());
        } else if let Some(n) = name.strip_prefix("refs/remotes/") {
            remote.push(n.to_owned());
        }
    }
    remote.retain(|r| {
        r.split_once('/')
            .is_none_or(|(_, n)| !local.iter().any(|l| l == n))
    });
    let of = |remote| move |name| Branch { name, remote };
    let local = local.into_iter().map(of(false));
    Ok(local.chain(remote.into_iter().map(of(true))).collect())
}

/// HEAD'in gösterdiği dal; ayrıksa commit'in kısa adı. Git çalıştırmaz.
fn head_name(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let name = head.strip_prefix("ref: refs/heads/");
    Some(name.map_or_else(|| head.chars().take(7).collect(), str::to_owned))
}

/// Git'in birleştirme için hazırladığı ileti.
fn merge_message(git_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(git_dir.join("MERGE_MSG")).ok()?;
    let lines: Vec<_> = text.lines().filter(|l| !l.starts_with('#')).collect();
    Some(lines.join("\n").trim().to_owned())
}

pub struct Checked {
    id: u64,
    took: Duration,
    repo: Option<Found>,
}

struct Found {
    root: PathBuf,
    head: Option<String>,
    stamp: Head,
    /// Yalnızca panel açıkken ya da depoda işlem yapıldıysa okunur.
    status: Option<Result<Status, Fail>>,
    merge: Option<String>,
}

type Open = (DocId, PathBuf, FileStamp);

pub enum ScmMsg {
    History(HistoryMsg),
    Checked(Checked),
    Done {
        root: PathBuf,
        result: Result<Done, Fail>,
        /// Diskteki hali değişen açık belgeler.
        moved: Vec<DiskChange>,
    },
    Branches {
        root: PathBuf,
        result: Result<Vec<Branch>, Fail>,
    },
}

pub struct Busy {
    pub label: T,
    /// Durdurulabiliyorsa bayrağı.
    pub cancel: Option<Cancel>,
}

/// Hangi depoya bakıldığını belirleyenler: etkin dosya, açık klasör, panelin açıklığı.
type Key = (Option<PathBuf>, Option<PathBuf>, bool);

#[derive(Default)]
pub struct Scm {
    pub root: Option<PathBuf>,
    pub head: Option<String>,
    /// Dal ya da commit değişince değişir.
    pub stamp: Option<Head>,
    pub status: Option<Result<Status, Fail>>,
    /// İlk okuma bitti.
    pub known: bool,
    key: Option<Key>,
    stale: bool,
    checking: bool,
    id: u64,
    last: Option<(Instant, Duration)>,
    /// Kullanıcının bu oturumda işlem yaptığı depolar.
    trusted: HashSet<PathBuf>,
    /// Depo başına yazılmakta olan commit iletisi.
    drafts: HashMap<PathBuf, String>,
    /// Yapılmakta olan commit'in iletisi; bitince taslak aynıysa silinir.
    sent: Option<String>,
    pub busy: Option<Busy>,
    queue: VecDeque<(PathBuf, Act)>,
    /// Son işlemin hatası; kapatılana ya da yeni işleme dek durur.
    pub error: Option<Fail>,
    /// İleti kutusu odağı alsın.
    pub focus: bool,
    /// Açılınca son commit ile karşılaştırılacak dosya.
    compare: Option<PathBuf>,
}

impl Scm {
    pub fn draft(&mut self) -> Option<&mut String> {
        Some(self.drafts.entry(self.root.clone()?).or_default())
    }
    pub fn refresh(&mut self) {
        self.stale = true;
    }
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        self.busy.is_none() && self.queue.is_empty() && !self.stale && !self.checking
    }
    pub fn ready(&self) -> Option<&Status> {
        self.status.as_ref()?.as_ref().ok()
    }
    /// Bu dosyayı Git işlemi değiştiriyor olabilir.
    pub fn is_changing(&self, file: &Path) -> bool {
        self.busy.is_some() && self.root.as_ref().is_some_and(|r| file.starts_with(r))
    }
}

impl App {
    pub fn scm_visible(&self) -> bool {
        self.settings.sidebar && self.settings.sidebar_view == SidebarView::Git
    }

    /// Depoyu ve durumunu güncel tutar, sıradaki işlemi başlatır.
    pub fn sync_scm(&mut self, ctx: &egui::Context) {
        let visible = self.scm_visible();
        // Eski sürüm açıkken panel, onun açıldığı depoda kalır.
        let old = self.ws.active_doc().is_some_and(|d| d.base_of.is_some());
        let file = match &self.scm.key {
            Some(k) if old => k.0.clone(),
            _ => self.active_path(),
        };
        let key = (file, self.tree.root.clone(), visible);
        if self.scm.key.as_ref() != Some(&key) {
            self.scm.key = Some(key);
            self.scm.stale = true;
        }
        if visible
            && ctx.input(|i| i.viewport().focused).unwrap_or(true)
            && let Some((at, took)) = self.scm.last
        {
            match POLL.max(took * 10).checked_sub(at.elapsed()) {
                Some(wait) => ctx.request_repaint_after(wait),
                None => self.scm.stale = true,
            }
        }
        if let Some(p) = self.scm.compare.clone() {
            if self.active_path().as_ref() != Some(&p) {
                self.scm.compare = None;
            } else if self.has_commit_text() {
                self.scm.compare = None;
                self.compare_with_commit();
            }
        }
        if self.scm.busy.is_some() {
            return;
        }
        if let Some((root, act)) = self.scm.queue.pop_front() {
            self.start_git(root, act);
        } else if self.scm.stale && !self.scm.checking {
            self.check_repo(visible);
        }
    }

    fn check_repo(&mut self, visible: bool) {
        let s = &mut self.scm;
        let Some((file, folder, _)) = s.key.clone() else {
            return;
        };
        (s.stale, s.checking) = (false, true);
        s.id += 1;
        let (id, trusted) = (s.id, s.trusted.clone());
        let none = move || {
            Msg::Scm(ScmMsg::Checked(Checked {
                id,
                took: Duration::ZERO,
                repo: None,
            }))
        };
        self.jobs.spawn(
            move |_| {
                let start = Instant::now();
                // Etkin dosyanın deposu, yoksa açık klasörünki.
                let folder = folder.map(|f| f.join("x"));
                let found = file.iter().chain(&folder).find_map(|p| find_repo(p));
                let repo = found.map(|r| {
                    let ongoing = Ongoing::of(&r.git_dir);
                    let known = trusted.contains(&r.root);
                    let status = (visible || known).then(|| {
                        let g = Runner {
                            root: &r.root,
                            cancel: None,
                        };
                        g.status(known).map(|s| Status { ongoing, ..s })
                    });
                    let merge = ongoing.filter(|o| *o == Ongoing::Merge);
                    Found {
                        head: head_name(&r.git_dir),
                        stamp: Head::of(&r.git_dir),
                        merge: merge.and_then(|_| merge_message(&r.git_dir)),
                        root: r.root,
                        status,
                    }
                });
                Msg::Scm(ScmMsg::Checked(Checked {
                    id,
                    took: start.elapsed(),
                    repo,
                }))
            },
            none,
        );
    }

    /// İşlemi sıraya koyar.
    pub fn git_act(&mut self, act: Act) {
        let root = match &act {
            Act::Init => self.tree.root.clone(),
            _ => self.scm.root.clone(),
        };
        if let Some(root) = root {
            self.scm.queue.push_back((root, act));
        }
    }

    fn start_git(&mut self, root: PathBuf, act: Act) {
        let cancel = Cancel::default();
        self.scm.error = None;
        self.scm.trusted.insert(root.clone());
        self.scm.busy = Some(Busy {
            label: act.label(),
            cancel: act.network().then(|| cancel.clone()),
        });
        let docs = self.ws.docs.values().filter(|d| !d.follow);
        let open: Vec<Open> = docs
            .filter_map(|d| Some((d.id, d.path.clone().filter(|p| p.starts_with(&root))?, d.stamp?)))
            .collect();
        let lost = root.clone();
        self.jobs.spawn(
            move |_| {
                let result = perform(&root, act, &cancel);
                Msg::Scm(ScmMsg::Done {
                    moved: crate::files::changes(&open),
                    root,
                    result,
                })
            },
            move || {
                Msg::Scm(ScmMsg::Done {
                    root: lost,
                    result: Err(Fail::Panic),
                    moved: vec![],
                })
            },
        );
    }

    pub fn on_scm(&mut self, m: ScmMsg) {
        match m {
            ScmMsg::History(h) => self.on_history(h),
            ScmMsg::Checked(c) => self.on_checked(c),
            ScmMsg::Done { root, result, moved } => {
                self.scm.busy = None;
                self.scm.stale = true;
                self.history.refresh();
                self.tree.refresh(&self.jobs);
                // Kaydedilmemiş belge için olağan "dosya değişti" sorusu sorulur.
                for (id, path, old, now) in moved {
                    let same = |d: &Document| d.stamp == Some(old) && d.path.as_ref() == Some(&path);
                    let d = self.ws.docs.get(&id);
                    if now.is_some() && d.is_some_and(|d| !d.is_dirty() && same(d)) {
                        self.reload(id, None);
                    } else {
                        self.jobs.send(Msg::Disk(vec![(id, path, old, now)]));
                    }
                }
                match result {
                    Ok(done) => self.git_done(&root, done),
                    Err(Fail::Cancelled) => self.scm.queue.clear(),
                    Err(e) => self.git_failed(e),
                }
            }
            ScmMsg::Branches { root, result } => match result {
                Ok(list) if self.scm.root.as_ref() == Some(&root) && !self.has_modal() => {
                    self.pick = Some(self.branch_pick(list));
                }
                Ok(_) => {}
                Err(e) => self.git_failed(e),
            },
        }
    }

    fn on_checked(&mut self, c: Checked) {
        let s = &mut self.scm;
        if s.id != c.id {
            return;
        }
        (s.checking, s.known) = (false, true);
        s.last = Some((Instant::now(), c.took));
        let Some(f) = c.repo else {
            (s.root, s.head, s.status, s.stamp) = (None, None, None, None);
            return;
        };
        if s.root.as_ref() != Some(&f.root) {
            (s.root, s.status) = (Some(f.root), None);
        }
        // Birleştirme başlayınca Git'in iletisi önerilir; silinirse yeniden yazılmaz.
        let was = s.ready().and_then(|s| s.ongoing);
        (s.head, s.status, s.stamp) = (f.head, f.status, Some(f.stamp));
        if let (Some(text), None) = (f.merge, was)
            && let Some(d) = s.draft().filter(|d| d.trim().is_empty())
        {
            *d = text;
        }
    }

    fn git_done(&mut self, root: &Path, done: Done) {
        match done.note {
            // Gönderme tek başına yapıldıysa ya da bu arada yazıldıysa taslak durur.
            Note::Committed | Note::Pushed | Note::OnlyCommitted => {
                let sent = self.scm.sent.take();
                if sent.is_some() && self.scm.drafts.get(root) == sent.as_ref() {
                    self.scm.drafts.remove(root);
                }
            }
            _ => {}
        }
        if let Some(text) = done.message {
            let d = self.scm.drafts.entry(root.to_path_buf()).or_default();
            if d.trim().is_empty() {
                *d = text;
            }
        }
        let note = match done.note {
            Note::None => None,
            Note::Committed | Note::OnlyCommitted => Some(T::GitCommitted),
            Note::Pushed => Some(T::GitPushed),
            Note::Pulled => Some(T::GitPulled),
            Note::UpToDate => Some(T::GitUpToDate),
            Note::Fetched => Some(T::GitFetched),
            Note::Stashed => Some(T::GitStashed),
        };
        if let Some(n) = note {
            self.toasts.info(self.t(n));
        }
        if let Some(e) = done.then {
            self.git_failed(e);
        }
    }

    /// Hatanın tamamı panelde durur.
    fn git_failed(&mut self, e: Fail) {
        self.scm.queue.clear();
        self.scm.sent = None;
        self.scm.error = Some(e);
        self.settings.sidebar = true;
        self.settings.sidebar_view = SidebarView::Git;
    }

    pub fn git_fail_text(&self, e: &Fail) -> String {
        let t = |k| self.t(k).to_owned();
        match e {
            Fail::Missing => t(T::GitMissing),
            Fail::Cancelled => t(T::GitCancelled),
            Fail::NoUpstream => t(T::GitNoUpstream),
            Fail::NoRemote => t(T::GitNoRemote),
            Fail::Rejected => t(T::GitRejected),
            Fail::Conflicts => t(T::GitConflicted),
            Fail::Markers(p) => fill(self.t(T::GitMarkers), &[p]),
            Fail::Git(text) => text.clone(),
            Fail::Panic => t(T::GitPanic),
        }
    }

    pub fn commit(&mut self, push: bool) {
        let Some(s) = self.scm.ready() else { return };
        let all = s.count(Area::Staged) == 0 && s.ongoing.is_none();
        if !self.can_commit() {
            return;
        }
        let message = self.scm.draft().map(|d| d.clone()).unwrap_or_default();
        self.scm.sent = Some(message.clone());
        self.git_act(Act::Commit { message, all, push });
    }

    pub fn can_commit(&mut self) -> bool {
        let written = self.scm.draft().is_some_and(|d| !d.trim().is_empty());
        let s = self.scm.ready();
        written
            && self.scm.busy.is_none()
            && s.is_some_and(|s| {
                s.count(Area::Conflict) == 0
                    && matches!(s.ongoing, None | Some(Ongoing::Merge))
                    && (!s.entries.is_empty() || s.ongoing.is_some())
            })
    }

    /// Yalnızca henüz gönderilmemiş commit geri alınır.
    pub fn can_undo_commit(&self) -> bool {
        self.scm
            .ready()
            .is_some_and(|s| !s.initial && s.ongoing.is_none() && (s.ahead > 0 || s.upstream.is_none()))
    }

    pub fn open_branches(&mut self) {
        let Some(root) = self.scm.root.clone() else { return };
        let lost = root.clone();
        self.jobs.spawn(
            move |_| {
                let result = branches(&root);
                Msg::Scm(ScmMsg::Branches { root, result })
            },
            move || {
                Msg::Scm(ScmMsg::Branches {
                    root: lost,
                    result: Err(Fail::Panic),
                })
            },
        );
    }

    fn branch_pick(&self, list: Vec<Branch>) -> Pick {
        let head = self.scm.head.as_deref();
        let items = list.into_iter().map(|b| {
            let detail = if b.remote { self.t(T::GitRemoteBranch) } else { "" };
            let current = !b.remote && head == Some(&b.name);
            let act = if b.remote { Act::Track } else { Act::Switch };
            let mut i = Item::new(b.name.clone(), PickAction::Git(act(b.name))).detail(detail.to_owned());
            i.current = current;
            i
        });
        let mut p = Pick::from_items(PickKind::Branches, items.collect());
        p.create = Some(self.t(T::GitNewBranch));
        p
    }

    /// Dosyayı açar; istenirse son commit ile karşılaştırır.
    pub fn open_entry(&mut self, path: &str, compare: bool) {
        let Some(root) = self.scm.root.clone() else { return };
        let file = root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if self.is_comparing() {
            self.end_compare();
        }
        self.open_path(file, None);
        // Yol açık belgeninkiyle büyük-küçük harf dışında aynıysa sekmedeki yazım geçerlidir.
        self.scm.compare = self.active_path().filter(|_| compare);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_parsed_with_spaces_renames_and_conflicts() {
        let out = [
            "# branch.oid 0123",
            "# branch.head özellik/a",
            "# branch.upstream origin/a",
            "# branch.ab +2 -13",
            "1 MM N... 100644 100644 100644 aa bb src/bir dosya.rs",
            "1 .D N... 100644 100644 000000 aa bb silinen",
            "2 R. N... 100644 100644 100644 aa bb R100 yeni ad.txt",
            "eski ad.txt",
            "u UU N... 100644 100644 100644 100644 aa bb cc çakışan dosya",
            "? yeni klasör/",
            "",
        ];
        let s = parse(out.join("\0").as_bytes());
        assert_eq!(s.branch.as_deref(), Some("özellik/a"));
        assert_eq!((s.ahead, s.behind, s.initial), (2, 13, false));
        let got: Vec<_> = s.entries.iter().map(|e| (e.area, e.sign, &*e.path)).collect();
        assert_eq!(
            got,
            [
                (Area::Staged, 'M', "src/bir dosya.rs"),
                (Area::Changed, 'M', "src/bir dosya.rs"),
                (Area::Changed, 'D', "silinen"),
                (Area::Staged, 'R', "yeni ad.txt"),
                (Area::Conflict, '!', "çakışan dosya"),
                (Area::Changed, 'U', "yeni klasör/"),
            ]
        );
        assert_eq!(s.entries[3].from.as_deref(), Some("eski ad.txt"));
        assert!(s.entries[5].is_dir());
        let s = parse(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert!(s.initial && s.branch.is_none() && s.upstream.is_none());
    }
}
