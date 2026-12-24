//! Git geçmişi: commit'ler, bir dosyanın eski halleri ve bunların karşılaştırılması.
use crate::app::App;
use crate::documents::{Document, OldVersion};
use crate::git::{Head, open_blob};
use crate::i18n::{T, fill, number};
use crate::jobs::Msg;
use crate::scm::{Fail, Runner, ScmMsg};
use rp_text::LoadedFile;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// Bir seferde okunan commit.
const PAGE: usize = 200;

/// Commit'in bir dosyada yaptığı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// `A`, `M`, `D`, `R`…
    pub sign: char,
    pub path: String,
    /// Yeniden adlandırıldıysa eski yolu.
    pub from: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    /// İlk üst commit; ilk commit'te yoktur.
    pub parent: Option<String>,
    pub author: String,
    pub time: i64,
    /// Yerel saatle tarih.
    pub date: String,
    /// Bu commit'i gösteren dallar ve etiketler.
    pub refs: String,
    pub message: String,
    /// Dosya geçmişinde o dosyanın değişikliği; birleştirme commit'inde olmayabilir.
    pub file: Option<Changed>,
}

impl Commit {
    pub fn title(&self) -> &str {
        self.message.lines().next().unwrap_or_default()
    }
}

pub fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

/// `--name-status -z` parçaları.
fn changes<'a>(mut parts: impl Iterator<Item = &'a str>) -> Vec<Changed> {
    let mut out = vec![];
    while let Some(sign) = parts.next().and_then(|s| s.chars().next()) {
        let first = parts.next().map(str::to_owned);
        let (from, path) = if matches!(sign, 'R' | 'C') {
            (first, parts.next().map(str::to_owned))
        } else {
            (None, first)
        };
        let Some(path) = path else { break };
        out.push(Changed { sign, path, from });
    }
    out
}

fn parse(out: &str) -> Vec<Commit> {
    let one = |text: &str| {
        let mut f = text.splitn(8, '\x1f');
        let mut next = || f.next().map(str::to_owned);
        let hash = next()?;
        let parent = next()?.split(' ').next().map(str::to_owned);
        let (author, time, date) = (next()?, next()?, next()?);
        let (refs, message) = (next()?, next()?);
        let files = next()?;
        let files = files.split('\0').map(str::trim_start);
        Some(Commit {
            hash,
            parent: parent.filter(|p| !p.is_empty()),
            author,
            time: time.parse().unwrap_or(0),
            date,
            refs: refs.replace("HEAD -> ", "").replace("tag: ", ""),
            message: message.trim().to_owned(),
            file: changes(files.filter(|f| !f.is_empty())).into_iter().next(),
        })
    };
    out.split('\x1e').skip(1).filter_map(one).collect()
}

/// Daldaki ya da dosyadaki commit'ler; `bool`, devamı olduğunu bildirir.
fn log(root: &Path, file: Option<&str>, skip: usize, take: usize) -> Result<Loaded, Fail> {
    let g = Runner { root, cancel: None };
    // Henüz commit yoksa `log` hata verir.
    if g.head().is_empty() {
        return Ok((vec![], false));
    }
    let (skip, take_one) = (format!("--skip={skip}"), format!("--max-count={}", take + 1));
    let mut args = vec![
        "log",
        "-z",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        // Ayarla açıldıysa her commit için imza programı çalışırdı.
        "--no-show-signature",
        "--date=format-local:%Y-%m-%d %H:%M",
        "--format=%x1e%H%x1f%P%x1f%an%x1f%at%x1f%ad%x1f%D%x1f%B%x1f",
        &skip,
        &take_one,
    ];
    if let Some(f) = file {
        args.extend(["--follow", "--name-status", "--", f]);
    }
    let out = g.exec(&args, None, true)?;
    let mut list = parse(&String::from_utf8_lossy(&out));
    let more = list.len() > take;
    list.truncate(take);
    Ok((list, more))
}

/// Commit'in değiştirdiği dosyalar; birleştirmede ilk üst commit'e göre.
fn files(root: &Path, c: &Commit) -> Result<Vec<Changed>, Fail> {
    let g = Runner { root, cancel: None };
    let mut args = vec![
        "diff-tree",
        "-r",
        "-z",
        "-M",
        "--no-commit-id",
        "--no-ext-diff",
        "--name-status",
    ];
    match &c.parent {
        Some(p) => args.extend([p.as_str(), &c.hash]),
        None => args.extend(["--root", &c.hash]),
    }
    let out = g.exec(&args, None, false)?;
    let out = String::from_utf8_lossy(&out);
    Ok(changes(out.split('\0').filter(|p| !p.is_empty())))
}

type Loaded = (Vec<Commit>, bool);

/// Karşılaştırmanın bir yanı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Side {
    /// Dosyanın o commit'teki hali. `None`: o commit'te dosya yok.
    Old { commit: Option<String>, path: String },
    /// Diskteki dosya.
    Today(PathBuf),
}

pub enum HistoryMsg {
    Log {
        id: u64,
        /// Baştan okundu; değilse listenin devamıdır.
        fresh: bool,
        result: Result<Loaded, Fail>,
    },
    Files {
        hash: String,
        result: Result<Vec<Changed>, Fail>,
    },
    Versions {
        id: u64,
        sides: [Side; 2],
        /// Sağ yanda gösterilecek satır.
        line: Option<usize>,
        texts: Option<Box<[Option<LoadedFile>; 2]>>,
    },
}

type Key = (PathBuf, Option<String>, Head);

/// Git panelindeki geçmiş.
#[derive(Default)]
pub struct History {
    pub open: bool,
    /// Yalnızca bu dosyanın geçmişi gösterilir; deponun köküne göre yolu.
    pub file: Option<String>,
    key: Option<Key>,
    id: u64,
    pub loading: bool,
    pub commits: Arc<Vec<Commit>>,
    pub more: bool,
    pub error: Option<Fail>,
    /// Açılmış commit ve dosyaları.
    pub expanded: Option<(String, Option<Arc<Vec<Changed>>>)>,
    /// Son istenen karşılaştırma; öncekilerin sonucu bırakılır.
    asked: u64,
}

impl History {
    /// Depoda işlem yapıldı; dallar ve commit'ler değişmiş olabilir.
    pub fn refresh(&mut self) {
        self.key = None;
    }
}

impl App {
    /// Geçmiş görünürken güncel tutar.
    pub fn sync_history(&mut self) {
        let (Some(root), Some(head)) = (&self.scm.root, self.scm.stamp) else {
            return;
        };
        let h = &mut self.history;
        if !h.open {
            return;
        }
        // Başka depoya geçildiyse dosya orada yoktur.
        if h.key.as_ref().is_some_and(|k| k.0 != *root) {
            (h.file, h.expanded) = (None, None);
            h.commits = Arc::default();
        }
        let same = |k: &Key| k.0 == *root && k.1 == h.file && k.2 == head;
        if h.key.as_ref().is_some_and(same) {
            return;
        }
        if h.key.as_ref().is_some_and(|k| k.1 != h.file) {
            (h.commits, h.expanded) = (Arc::default(), None);
        }
        h.key = Some((root.clone(), h.file.clone(), head));
        // Yenilenirken kullanıcının indiği yer kaybolmasın.
        let take = h.commits.len().max(PAGE);
        self.load_history(0, take);
    }

    pub fn more_history(&mut self) {
        if self.history.more && !self.history.loading {
            self.load_history(self.history.commits.len(), PAGE);
        }
    }

    fn load_history(&mut self, skip: usize, take: usize) {
        let h = &mut self.history;
        let Some((root, file, _)) = h.key.clone() else {
            return;
        };
        h.id += 1;
        h.loading = true;
        let (id, fresh) = (h.id, skip == 0);
        let done = move |result| Msg::Scm(ScmMsg::History(HistoryMsg::Log { id, fresh, result }));
        self.jobs.spawn(
            move |_| done(log(&root, file.as_deref(), skip, take)),
            move || done(Err(Fail::Panic)),
        );
    }

    /// Commit'in dosyalarını açar ya da kapatır.
    pub fn toggle_commit(&mut self, c: &Commit) {
        let h = &mut self.history;
        if h.expanded.take_if(|e| e.0 == c.hash).is_some() {
            return;
        }
        let Some(root) = self.scm.root.clone() else { return };
        h.expanded = Some((c.hash.clone(), None));
        let (c, hash) = (c.clone(), c.hash.clone());
        self.jobs.spawn(
            move |_| {
                let result = files(&root, &c);
                Msg::Scm(ScmMsg::History(HistoryMsg::Files { hash: c.hash, result }))
            },
            move || {
                let result = Err(Fail::Panic);
                Msg::Scm(ScmMsg::History(HistoryMsg::Files { hash, result }))
            },
        );
    }

    /// Panelde dalın ya da etkin dosyanın geçmişini açar.
    pub fn open_history(&mut self, file: bool) {
        let path = self.active_path().filter(|_| file);
        let root = self.scm.root.clone().unwrap_or_default();
        let path = path.and_then(|p| Some(relative(p.strip_prefix(root).ok()?)));
        if file && path.is_none() {
            return;
        }
        self.settings.sidebar = true;
        self.settings.sidebar_view = crate::settings::SidebarView::Git;
        self.history.open = true;
        self.history.file = path;
    }

    /// Commit'in bu dosyada yaptığı değişiklik.
    pub fn show_commit_change(&mut self, c: &Commit, f: &Changed) {
        let before = c.parent.clone().filter(|_| !matches!(f.sign, 'A'));
        let after = (f.sign != 'D').then(|| c.hash.clone());
        self.compare_versions(
            [
                Side::Old {
                    commit: before,
                    path: f.from.clone().unwrap_or_else(|| f.path.clone()),
                },
                Side::Old {
                    commit: after,
                    path: f.path.clone(),
                },
            ],
            None,
        );
    }

    /// Dosyanın o commit'teki halini diskteki haliyle karşılaştırır.
    pub fn compare_with_today(&mut self, commit: &str, path: &str, today: PathBuf) {
        let old = Side::Old {
            commit: Some(commit.to_owned()),
            path: path.to_owned(),
        };
        self.compare_versions([old, Side::Today(today)], None);
    }

    /// Deponun köküne göre yolun diskteki yeri; dosya yoksa `None`.
    pub fn today(&self, path: &str) -> Option<PathBuf> {
        let file = self.scm.root.as_ref()?;
        let file = file.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
        file.is_file().then_some(file)
    }

    pub fn compare_versions(&mut self, sides: [Side; 2], line: Option<usize>) {
        let Some(root) = self.scm.root.clone() else { return };
        self.history.asked += 1;
        let id = self.history.asked;
        let lost = sides.clone();
        self.jobs.spawn(
            move |_| {
                let read = |s: &Side| match s {
                    Side::Old {
                        commit: Some(c),
                        path,
                    } => open_blob(&root, &format!("{c}:{path}"), None).map(Some),
                    _ => Some(None),
                };
                let texts = read(&sides[0]).zip(read(&sides[1]));
                Msg::Scm(ScmMsg::History(HistoryMsg::Versions {
                    id,
                    texts: texts.map(|(a, b)| Box::new([a, b])),
                    sides,
                    line,
                }))
            },
            move || {
                Msg::Scm(ScmMsg::History(HistoryMsg::Versions {
                    id,
                    sides: lost,
                    line,
                    texts: None,
                }))
            },
        );
    }

    pub fn on_history(&mut self, m: HistoryMsg) {
        let h = &mut self.history;
        match m {
            HistoryMsg::Log { id, fresh, result } if id == h.id => {
                h.loading = false;
                match result {
                    Ok((list, more)) => {
                        (h.more, h.error) = (more, None);
                        if fresh {
                            h.commits = Arc::new(list);
                        } else {
                            Arc::make_mut(&mut h.commits).extend(list);
                        }
                    }
                    Err(e) => (h.more, h.error) = (false, Some(e)),
                }
            }
            HistoryMsg::Files { hash, result } => {
                let Some(e) = h.expanded.as_mut().filter(|e| e.0 == hash) else {
                    return;
                };
                match result {
                    Ok(list) => e.1 = Some(Arc::new(list)),
                    Err(e) => (h.expanded, h.error) = (None, Some(e)),
                }
            }
            HistoryMsg::Versions {
                id,
                sides,
                line,
                texts,
            } if id == h.asked => match texts {
                Some(texts) => self.show_versions(sides, *texts, line),
                None => self.toasts.error(self.t(T::VersionUnread)),
            },
            _ => {}
        }
    }

    fn show_versions(&mut self, sides: [Side; 2], texts: [Option<LoadedFile>; 2], line: Option<usize>) {
        // Önceki karşılaştırmanın salt okunur belgeleri kapanır.
        self.end_compare();
        let mut ids = vec![];
        let mut editable = false;
        for (side, text) in sides.into_iter().zip(texts) {
            match side {
                Side::Today(path) => {
                    self.open_path(path, None);
                    editable = true;
                    ids.extend(self.ws.active_id());
                }
                Side::Old { commit, path } => {
                    let mut d = Document::new(0);
                    if let Some(f) = text {
                        (d.buffer, d.format, d.saved_format) = (f.buffer, f.format, f.format);
                    }
                    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                    let first = d.buffer.snapshot();
                    let first = first.read(0..first.len().min(200));
                    let first = String::from_utf8_lossy(&first);
                    let first = first.lines().next().unwrap_or_default();
                    d.set_language(rp_syntax::detect(Some(Path::new(&path)), first));
                    d.base_of = Some(OldVersion {
                        name,
                        commit: Some(
                            commit
                                .map_or_else(|| self.t(T::VersionNone).to_owned(), |c| short(&c).to_owned()),
                        ),
                    });
                    ids.push(self.ws.add(d));
                }
            }
        }
        let [left, right] = ids[..] else { return };
        self.start_compare(left, right);
        if let Some(c) = &mut self.compare {
            c.line = line;
        }
        if editable || line.is_some() {
            self.ws.focused = 1;
            self.show_active();
        }
    }

    /// "3 gün önce" gibi.
    pub fn ago(&self, time: i64) -> String {
        let now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
        let (name, n) = age(now - time);
        fill(self.t(name), &[&number(n)])
    }
}

/// Depo yolları her sistemde `/` ile yazılır.
fn relative(p: &Path) -> String {
    let p = p.to_string_lossy();
    if cfg!(windows) {
        p.replace('\\', "/")
    } else {
        p.into_owned()
    }
}

fn age(secs: i64) -> (T, usize) {
    let secs = secs.max(0) as usize;
    let days = secs / 86_400;
    let (one, many, n) = match (secs, days) {
        (..60, _) => return (T::AgoNow, 0),
        (..3_600, _) => (T::AgoMinute, T::AgoMinutes, secs / 60),
        (..86_400, _) => (T::AgoHour, T::AgoHours, secs / 3_600),
        (_, ..30) => (T::AgoDay, T::AgoDays, days),
        (_, ..365) => (T::AgoMonth, T::AgoMonths, days / 30),
        _ => (T::AgoYear, T::AgoYears, days / 365),
    };
    (if n == 1 { one } else { many }, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_is_parsed_with_renames_and_long_messages() {
        let out = "\x1eaaaaaaaaaa\x1fbbbb cccc\x1fAda\x1f1700000000\x1f2023-11-15 01:13\x1fHEAD -> ana, tag: v1\x1fbaşlık\n\ngövde\n\x1f\0\nR100\0eski ad.txt\0yeni.txt\0\
                   \x1ebbbb\x1f\x1fCem\x1f1600000000\x1f2020-09-13 15:26\x1f\x1filk\n\x1f\0\nA\0eski ad.txt\0";
        let c = parse(out);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].title(), c[0].parent.as_deref()), ("başlık", Some("bbbb")));
        assert_eq!(c[0].message, "başlık\n\ngövde");
        assert_eq!(
            c[0].file,
            Some(Changed {
                sign: 'R',
                path: "yeni.txt".into(),
                from: Some("eski ad.txt".into()),
            })
        );
        assert_eq!((c[1].parent.as_deref(), short(&c[0].hash)), (None, "aaaaaaa"));
    }

    #[test]
    fn ages_are_rounded_down() {
        assert_eq!(age(-5).0, T::AgoNow);
        assert_eq!(age(119), (T::AgoMinute, 1));
        assert_eq!(age(7_200), (T::AgoHours, 2));
        assert_eq!(age(86_400), (T::AgoDay, 1));
        assert_eq!(age(364 * 86_400), (T::AgoMonths, 12));
        assert_eq!(age(800 * 86_400), (T::AgoYears, 2));
    }
}
