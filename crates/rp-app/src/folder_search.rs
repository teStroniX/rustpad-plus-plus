//! Klasörde arama: sonuçlar bulundukça akar, açık belgeler düzenlendikçe güncel kalır.
use crate::app::App;
use crate::documents::{DocKey, Document, Goto, path_key};
use crate::folder_replace::Undo;
use crate::i18n::Lang;
use crate::jobs::{Fault, Jobs, Msg};
use crate::settings::SidebarView;
use rp_search::{Cancel, FileHits, FolderHit, FolderQuery, Matcher, OpenFile, Query, Replacement};
use rp_text::{FileStamp, Snapshot};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_HITS: usize = 50_000;
/// Yazmaya bu kadar ara verilince aranır.
const TYPING: Duration = Duration::from_millis(150);
/// Düzenlenen açık belge bu kadar sonra yeniden taranır; büyük belgede daha seyrek.
const EDITING: Duration = Duration::from_millis(250);
const EDITING_LARGE: Duration = Duration::from_secs(1);
const LARGE: usize = 8 << 20;
const MAX_HISTORY: usize = 50;

pub enum FolderMsg {
    Found {
        id: u64,
        files: Vec<FileHits>,
        done: Option<Done>,
    },
    /// Tek dosyanın yeniden taranması.
    File {
        id: u64,
        key: String,
        doc: Option<DocKey>,
        found: FileHits,
        /// Az önce yazılan yeni metinler; içlerindeki eşleşmeler gösterilmez.
        hide: Vec<Range<usize>>,
    },
}

pub struct Done {
    pub error: Option<FolderError>,
    pub truncated: bool,
}

pub enum FolderError {
    Search(rp_search::SearchError),
    Panic,
}

impl FolderError {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Self::Search(e) => e.message(lang.is_turkish()),
            Self::Panic => Fault::Panic.text(lang),
        }
    }
}

pub struct Hit {
    pub hit: FolderHit,
    /// Listeden çıkarıldı ya da değiştirildi.
    pub hidden: bool,
}

pub struct Group {
    pub path: Arc<Path>,
    pub key: String,
    pub name: String,
    /// Arama köküne göreli klasör.
    pub dir: String,
    /// Diskteki hangi içerikte bulunduğu; açık belgede `doc`.
    pub stamp: Option<FileStamp>,
    pub doc: Option<DocKey>,
    pub hits: Vec<Hit>,
    /// Gösterilen eşleşme sayısı.
    pub live: usize,
    pub collapsed: bool,
}

impl Group {
    fn count(&mut self) {
        self.live = self.hits.iter().filter(|h| !h.hidden).count();
    }

    /// Yeni tarama sonucunu alır. Listeden çıkarılmış eşleşmeler, satırları değişmediyse
    /// çıkarılmış kalır.
    pub fn merge(&mut self, found: Vec<FolderHit>, hide: &[Range<usize>]) {
        // Aynı satır metni birden çok kez geçebilir; sıra numarası onları ayırır.
        fn place<'a>(
            seen: &mut HashMap<(&'a str, usize), usize>,
            h: &'a FolderHit,
        ) -> (&'a str, usize, usize) {
            let n = seen.entry((&h.text, h.highlight.start)).or_default();
            *n += 1;
            (&h.text, h.highlight.start, *n)
        }
        let mut seen = HashMap::new();
        let mut hidden = HashSet::new();
        for h in &self.hits {
            let at = place(&mut seen, &h.hit);
            if h.hidden {
                hidden.insert(at);
            }
        }
        let mut seen = HashMap::new();
        let mut hide = hide.iter().peekable();
        let flags: Vec<bool> = found
            .iter()
            .map(|h| {
                while hide.next_if(|r| r.end <= h.range.start).is_some() {}
                let new = hide.peek().is_some_and(|r| r.start < h.range.end);
                hidden.contains(&place(&mut seen, h)) || new
            })
            .collect();
        let hits = found.into_iter().zip(flags);
        self.hits = hits.map(|(hit, hidden)| Hit { hit, hidden }).collect();
        self.count();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    File(usize),
    Hit(usize, usize),
}

#[derive(Default)]
pub struct FolderSearch {
    pub focus: bool,
    /// Kullanıcının seçtiği klasör; yoksa açık klasör aranır.
    pub root: Option<PathBuf>,
    pub query: Query,
    pub include: String,
    pub exclude: String,
    pub open_only: bool,
    pub replacement: Replacement,
    pub show_replace: bool,
    /// Klasör ve dosya kalıpları görünür.
    pub show_filters: bool,
    pub running: bool,
    pub searched: bool,
    pub truncated: bool,
    pub error: Option<FolderError>,
    pub groups: Vec<Group>,
    pub total: usize,
    pub files: usize,
    pub rows: Vec<Row>,
    /// Son gidilen eşleşme: dosya ve eşleşmenin başı.
    pub current: Option<(String, usize)>,
    /// Seçili satır görünür yapılsın.
    pub reveal: bool,
    /// Sonuçları üreten sorgu; önizleme ve değiştirme onunla yapılır.
    pub matcher: Option<Matcher>,
    pub replacing: bool,
    pub undo: Option<Undo>,
    /// Son aramalar; en yenisi sondadır.
    pub history: Vec<String>,
    pub history_at: Option<usize>,
    /// Yazma durunca aranacak an.
    pub due: Option<Instant>,
    /// Sonuçların göreli olduğu klasör.
    base: PathBuf,
    /// Yeni aramanın ilk sonucuna dek eski sonuçlar durur.
    stale: bool,
    index: HashMap<String, usize>,
    /// Aramaya verilen açık belgeler.
    given: HashMap<String, DocKey>,
    /// Yeniden taranmayı bekleyen sürümler ve ilk görüldükleri an.
    waiting: HashMap<String, (DocKey, Instant)>,
    scanning: HashSet<String>,
    pub id: u64,
    cancel: Cancel,
}

impl FolderSearch {
    pub fn stop(&mut self) {
        self.cancel.cancel();
        self.running = false;
        self.due = None;
    }
    /// Sonuçları temizler; sorgu kalır.
    pub fn clear(&mut self) {
        self.stop();
        self.id += 1;
        self.forget();
        self.searched = false;
        self.error = None;
    }
    fn forget(&mut self) {
        self.groups.clear();
        self.index.clear();
        self.rows.clear();
        self.waiting.clear();
        self.scanning.clear();
        (self.total, self.files) = (0, 0);
        self.truncated = false;
        self.stale = false;
        self.current = None;
    }
    pub fn typed(&mut self) {
        self.history_at = None;
        self.due = Some(Instant::now() + TYPING);
    }
    /// Aramayı geçmişe ekler.
    pub fn remember(&mut self) {
        let p = &self.query.pattern;
        if !p.is_empty() && self.history.last() != Some(p) {
            let p = p.clone();
            self.history.retain(|h| *h != p);
            self.history.push(p);
            if self.history.len() > MAX_HISTORY {
                self.history.remove(0);
            }
        }
    }
    /// Geçmişte bir önceki (sonraki) aramayı kutuya getirir.
    pub fn recall(&mut self, back: bool) -> bool {
        let n = self.history.len();
        let at = match (self.history_at, back) {
            (None, true) => {
                let last = self.history.last() == Some(&self.query.pattern);
                n.checked_sub(1 + usize::from(last))
            }
            (Some(i), true) => i.checked_sub(1),
            (Some(i), false) => Some(i + 1).filter(|i| *i < n),
            (None, false) => None,
        };
        let Some(i) = at else { return false };
        self.query.pattern.clone_from(&self.history[i]);
        self.typed();
        self.history_at = Some(i);
        true
    }

    pub fn start(&mut self, jobs: &Jobs, q: FolderQuery, open: Vec<(OpenFile, DocKey)>) {
        self.stop();
        self.id += 1;
        self.cancel = Cancel::default();
        self.error = None;
        if self.query.pattern.is_empty() {
            return self.clear();
        }
        self.matcher = Matcher::new(&q.query).ok();
        self.base.clone_from(&q.root);
        (self.running, self.searched, self.stale) = (true, true, true);
        self.given = open.iter().map(|(f, k)| (path_key(&f.path), *k)).collect();
        let open: Vec<_> = open.into_iter().map(|o| o.0).collect();
        let (id, cancel) = (self.id, self.cancel.clone());
        jobs.spawn(
            move |jobs| {
                let batch = Mutex::new((Vec::new(), Instant::now()));
                let count = AtomicUsize::new(0);
                let truncated = AtomicBool::new(false);
                let sink = |mut f: FileHits| {
                    let before = count.fetch_add(f.hits.len(), Ordering::Relaxed);
                    let room = MAX_HITS.saturating_sub(before);
                    if f.hits.len() > room {
                        truncated.store(true, Ordering::Relaxed);
                        cancel.cancel();
                        f.hits.truncate(room);
                        if room == 0 {
                            return;
                        }
                    }
                    let Ok(mut b) = batch.lock() else { return };
                    b.0.push(f);
                    if b.1.elapsed() > Duration::from_millis(60) {
                        b.1 = Instant::now();
                        jobs.send(Msg::Folder(FolderMsg::Found {
                            id,
                            files: std::mem::take(&mut b.0),
                            done: None,
                        }));
                    }
                };
                let error = rp_search::search_folder(&q, &open, &cancel, &sink).err();
                Msg::Folder(FolderMsg::Found {
                    id,
                    files: batch.into_inner().map(|b| b.0).unwrap_or_default(),
                    done: Some(Done {
                        error: error.map(FolderError::Search),
                        truncated: truncated.into_inner(),
                    }),
                })
            },
            move || {
                Msg::Folder(FolderMsg::Found {
                    id,
                    files: vec![],
                    done: Some(Done {
                        error: Some(FolderError::Panic),
                        truncated: false,
                    }),
                })
            },
        );
    }

    pub fn on_msg(&mut self, msg: FolderMsg) {
        match msg {
            FolderMsg::Found { id, files, done } if id == self.id => {
                if self.stale {
                    self.forget();
                }
                for f in files {
                    self.add(f);
                }
                if let Some(d) = done {
                    self.running = false;
                    self.error = d.error;
                    self.truncated = d.truncated;
                }
                self.sort();
                self.layout();
            }
            FolderMsg::File {
                id,
                key,
                doc,
                found,
                hide,
            } if id == self.id => {
                self.scanning.remove(&key);
                self.update(&key, doc, found, &hide);
            }
            _ => {}
        }
    }

    fn add(&mut self, f: FileHits) {
        let key = path_key(&f.path);
        let g = match self.index.get(&key) {
            Some(&g) => g,
            None => {
                let name = f.path.file_name().unwrap_or_default().to_string_lossy();
                let dir = f.path.parent().unwrap_or(&f.path);
                let dir = dir.strip_prefix(&self.base).unwrap_or(dir);
                self.groups.push(Group {
                    name: name.into_owned(),
                    dir: dir.to_string_lossy().into_owned(),
                    path: f.path,
                    stamp: f.stamp,
                    doc: self.given.get(&key).copied().filter(|_| f.stamp.is_none()),
                    key: key.clone(),
                    hits: vec![],
                    live: 0,
                    collapsed: false,
                });
                self.index.insert(key, self.groups.len() - 1);
                self.groups.len() - 1
            }
        };
        let g = &mut self.groups[g];
        g.live += f.hits.len();
        g.hits
            .extend(f.hits.into_iter().map(|hit| Hit { hit, hidden: false }));
    }

    /// Paralel taramada dosyalar karışık gelir; klasördekiler alt klasörlerden önce listelenir.
    fn sort(&mut self) {
        self.groups.sort_by_cached_key(|g| {
            let (dir, name) = g
                .key
                .rsplit_once(std::path::MAIN_SEPARATOR)
                .unwrap_or(("", &g.key));
            // Ayraç, adlarda geçebilen her karakterden önce gelsin.
            (dir.replace(std::path::MAIN_SEPARATOR, "\0"), name.to_owned())
        });
        let keys = self.groups.iter().enumerate();
        self.index = keys.map(|(i, g)| (g.key.clone(), i)).collect();
    }

    /// Dosyanın yeni sonucunu yerine koyar.
    pub fn update(&mut self, key: &str, doc: Option<DocKey>, found: FileHits, hide: &[Range<usize>]) {
        let Some(&g) = self.index.get(key) else { return };
        let g = &mut self.groups[g];
        (g.doc, g.stamp) = (doc, found.stamp);
        g.merge(found.hits, hide);
        self.layout();
    }

    /// Yeniden tarama bekleyen dosya yok.
    #[cfg(test)]
    pub fn is_synced(&self) -> bool {
        self.waiting.is_empty() && self.scanning.is_empty()
    }

    pub fn group_of(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }

    pub fn layout(&mut self) {
        self.rows.clear();
        (self.total, self.files) = (0, 0);
        for (g, group) in self.groups.iter().enumerate().filter(|(_, g)| g.live > 0) {
            self.rows.push(Row::File(g));
            self.total += group.live;
            self.files += 1;
            if !group.collapsed {
                let shown = group.hits.iter().enumerate().filter(|(_, h)| !h.hidden);
                self.rows.extend(shown.map(|(h, _)| Row::Hit(g, h)));
            }
        }
    }

    /// Eşleşmeyi ya da dosyayı listeden çıkarır; değiştirme de onu atlar.
    pub fn dismiss(&mut self, row: Row) {
        match row {
            Row::File(g) => self.groups[g].hits.iter_mut().for_each(|h| h.hidden = true),
            Row::Hit(g, h) => self.groups[g].hits[h].hidden = true,
        }
        let (Row::File(g) | Row::Hit(g, _)) = row;
        self.groups[g].count();
        self.layout();
    }

    /// Hepsi kapalıysa açar, değilse kapatır.
    pub fn toggle_all(&mut self) {
        let close = self.groups.iter().any(|g| g.live > 0 && !g.collapsed);
        self.groups.iter_mut().for_each(|g| g.collapsed = close);
        self.layout();
    }

    /// Son gidilenden sonraki (önceki) eşleşme; uçta başa döner.
    pub fn step(&self, forward: bool) -> Option<(usize, usize)> {
        let all = || {
            self.groups.iter().enumerate().flat_map(|(g, group)| {
                let shown = group.hits.iter().enumerate().filter(|(_, h)| !h.hidden);
                shown.map(move |(h, hit)| (g, h, hit.hit.range.start))
            })
        };
        let at = self
            .current
            .as_ref()
            .and_then(|(k, start)| Some((*self.index.get(k)?, *start)));
        let found = match (at, forward) {
            (Some(at), true) => all().find(|x| (x.0, x.2) > at),
            (Some(at), false) => all().take_while(|x| (x.0, x.2) < at).last(),
            (None, _) => None,
        };
        let end = || if forward { all().next() } else { all().last() };
        found.or_else(end).map(|x| (x.0, x.1))
    }
}

/// Aramanın içeriğini bildiği belge.
fn searchable(d: &Document) -> Option<(String, DocKey, Snapshot)> {
    let plain = d.opened && !d.loading && !d.locked && d.secret.is_none();
    let path = d.path.as_ref().filter(|_| plain)?;
    Some((path_key(path), d.key(), d.buffer.snapshot()))
}

impl App {
    /// Aranacak klasör.
    pub fn search_root(&self) -> Option<PathBuf> {
        let chosen = self.folder.root.clone().or_else(|| self.tree.root.clone());
        let root = chosen.or_else(|| crate::app::parent_dir(self.active_path().as_deref()))?;
        Some(std::path::absolute(&root).unwrap_or(root))
    }

    /// Paneli açar ve arama kutusuna geçer. Seçili metin aranacak metin olur.
    pub fn open_folder_search(&mut self, replace: bool) {
        if let Some(s) = self.selected_line_text()
            && s != self.folder.query.pattern
            && !self.jobs.context().text_edit_focused()
        {
            self.folder.query.pattern = if self.folder.query.regex {
                crate::actions::escape_regex(&s)
            } else {
                s
            };
            self.folder.typed();
            self.folder.due = Some(Instant::now());
        }
        self.folder.show_replace |= replace;
        self.settings.sidebar = true;
        self.settings.sidebar_view = SidebarView::Search;
        self.folder.focus = true;
        self.focus_editor = false;
    }

    /// Aramayı `dir` klasörüyle sınırlar.
    pub fn search_in(&mut self, dir: &Path) {
        let Some(root) = self.tree.root.clone() else {
            return;
        };
        if let Ok(p) = dir.strip_prefix(&root) {
            self.folder.root = None;
            let p = p.to_string_lossy().replace('\\', "/");
            self.folder.include = if p.is_empty() { p } else { format!("./{p}") };
            self.folder.show_filters = true;
            self.folder.typed();
            self.open_folder_search(false);
        }
    }

    pub fn start_folder_search(&mut self) {
        self.folder.due = None;
        let root = self.search_root();
        let Some(root) = root.or_else(|| self.folder.open_only.then(PathBuf::new)) else {
            return;
        };
        let f = &self.folder;
        let q = FolderQuery {
            root,
            query: f.query.clone(),
            include: f.include.clone(),
            exclude: f.exclude.clone(),
            respect_gitignore: self.settings.search_respects_gitignore,
            open_only: f.open_only,
        };
        let open = self.ws.docs.values().filter_map(|d| {
            let (_, key, text) = searchable(d)?;
            let path = d.path.clone()?;
            Some((OpenFile { path, text }, key))
        });
        let open = open.collect();
        self.folder.start(&self.jobs, q, open);
    }

    /// Yazma durunca arar; açık belgelerin sonuçlarını içerikleriyle eşit tutar.
    pub fn sync_folder(&mut self) {
        let ctx = self.jobs.context().clone();
        if let Some(due) = self.folder.due {
            match due.checked_duration_since(Instant::now()) {
                Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
                _ => self.start_folder_search(),
            }
        }
        if self.folder.running || self.folder.groups.is_empty() {
            return;
        }
        let mut again = vec![];
        let mut open = HashSet::new();
        for d in self.ws.docs.values() {
            let Some(path) = &d.path else { continue };
            let key = path_key(path);
            let f = &mut self.folder;
            let Some(g) = f.group_of(&key).map(|g| &f.groups[g]) else {
                continue;
            };
            open.insert(key.clone());
            let Some((_, now, text)) = searchable(d) else {
                continue;
            };
            if g.doc == Some(now) || f.scanning.contains(&key) {
                f.waiting.remove(&key);
                continue;
            }
            // Yeni açılan belge hemen eşlenir, yazılan belge ara verilince.
            if g.doc
                .is_some_and(|k| k.id == now.id && k.generation == now.generation)
            {
                let since = match f.waiting.get(&key) {
                    Some((k, at)) if *k == now => *at,
                    _ => {
                        f.waiting.insert(key.clone(), (now, Instant::now()));
                        Instant::now()
                    }
                };
                let wait = if text.len() > LARGE {
                    EDITING_LARGE
                } else {
                    EDITING
                };
                if let Some(left) = wait.checked_sub(since.elapsed()).filter(|l| !l.is_zero()) {
                    ctx.request_repaint_after(left);
                    continue;
                }
            }
            again.push((key, Some((now, text))));
        }
        let f = &self.folder;
        let closed = f.groups.iter().filter(|g| g.doc.is_some());
        let closed = closed.filter(|g| !open.contains(&g.key) && !f.scanning.contains(&g.key));
        again.extend(closed.map(|g| (g.key.clone(), None)));
        for (key, doc) in again {
            self.rescan(key, doc, vec![]);
        }
    }

    /// Tek dosyayı yeniden tarar: açıksa metnini, değilse diskteki halini.
    pub fn rescan(&mut self, key: String, doc: Option<(DocKey, Snapshot)>, hide: Vec<Range<usize>>) {
        let f = &mut self.folder;
        let (Some(g), Some(m)) = (f.group_of(&key), f.matcher.clone()) else {
            return;
        };
        let (path, id) = (f.groups[g].path.clone(), f.id);
        f.waiting.remove(&key);
        f.scanning.insert(key.clone());
        let failed = FolderMsg::File {
            id,
            key: key.clone(),
            doc: doc.as_ref().map(|d| d.0),
            found: FileHits {
                path: path.clone(),
                stamp: None,
                hits: vec![],
            },
            hide: vec![],
        };
        self.jobs.spawn(
            move |_| {
                let text = doc.as_ref().map(|d| &d.1);
                Msg::Folder(FolderMsg::File {
                    id,
                    key,
                    found: rp_search::search_file(&m, &path, text, MAX_HITS),
                    doc: doc.as_ref().map(|d| d.0),
                    hide,
                })
            },
            move || Msg::Folder(failed),
        );
    }

    /// Klasör araması sonucuna gider.
    pub fn open_hit(&mut self, group: usize, hit: usize) {
        let Some(g) = self.folder.groups.get(group) else {
            return;
        };
        let h = &g.hits[hit].hit;
        let (path, line, range) = (g.path.to_path_buf(), h.line, h.range.clone());
        // İçerik aramadan sonra değiştiyse ofsetler tutmaz.
        let id = self.ws.find_path(&path);
        let edited = id.is_some_and(|id| {
            let d = &self.ws.docs[&id];
            g.doc != Some(d.key()) && d.is_dirty()
        });
        self.folder.current = Some((g.key.clone(), range.start));
        let goto = if edited {
            Goto::Line(line, 0)
        } else {
            Goto::Range(range, line)
        };
        self.open_path(path, Some(goto));
    }

    pub fn step_hit(&mut self, forward: bool) {
        if let Some((g, h)) = self.folder.step(forward) {
            if std::mem::take(&mut self.folder.groups[g].collapsed) {
                self.folder.layout();
            }
            self.folder.reveal = true;
            self.open_hit(g, h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(start: usize, text: &str) -> FolderHit {
        FolderHit {
            line: start,
            text: text.into(),
            highlight: 0..1,
            range: start..start + 1,
        }
    }
    fn file(path: &str, starts: &[usize]) -> FileHits {
        FileHits {
            path: Path::new(path).into(),
            stamp: None,
            hits: starts.iter().map(|s| hit(*s, "x")).collect(),
        }
    }
    fn found(id: u64, files: Vec<FileHits>, end: bool) -> FolderMsg {
        let done = end.then_some(Done {
            error: None,
            truncated: false,
        });
        FolderMsg::Found { id, files, done }
    }
    fn sample() -> FolderSearch {
        let mut f = FolderSearch {
            id: 2,
            running: true,
            ..Default::default()
        };
        f.on_msg(found(1, vec![file("eski", &[0])], false));
        assert_eq!(f.total, 0);
        f.on_msg(found(2, vec![file("z/b", &[1]), file("c", &[2])], false));
        f.on_msg(found(2, vec![file("c", &[5]), file("a", &[])], true));
        f
    }

    #[test]
    fn files_are_sorted_and_empty_ones_hidden() {
        let mut f = sample();
        assert!(!f.running && f.error.is_none());
        let names: Vec<_> = f.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["a", "c", "b"]);
        use Row::*;
        assert_eq!(f.rows, [File(1), Hit(1, 0), Hit(1, 1), File(2), Hit(2, 0)]);
        assert_eq!((f.total, f.files), (3, 2));
        f.toggle_all();
        assert_eq!(f.rows, [File(1), File(2)]);
        f.toggle_all();
        f.dismiss(Hit(1, 0));
        assert_eq!(f.rows, [File(1), Hit(1, 1), File(2), Hit(2, 0)]);
        f.dismiss(File(2));
        assert_eq!((f.total, f.files), (1, 1));
    }

    #[test]
    fn stepping_wraps_over_visible_matches() {
        let mut f = sample();
        assert_eq!((f.step(true), f.step(false)), (Some((1, 0)), Some((2, 0))));
        f.current = Some((f.groups[1].key.clone(), 5));
        assert_eq!((f.step(true), f.step(false)), (Some((2, 0)), Some((1, 0))));
        f.current = Some((f.groups[2].key.clone(), 1));
        assert_eq!(f.step(true), Some((1, 0)));
        f.dismiss(Row::Hit(1, 0));
        assert_eq!(f.step(true), Some((1, 1)));
    }

    #[test]
    fn dismissed_matches_stay_dismissed_after_edits() {
        let mut f = sample();
        let g = &mut f.groups[1];
        g.merge(vec![hit(0, "aynı"), hit(5, "aynı"), hit(9, "öteki")], &[]);
        g.hits[1].hidden = true;
        // Üste bir satır eklendi; ikinci "aynı" yine gizli.
        g.merge(
            vec![hit(1, "yeni"), hit(3, "aynı"), hit(8, "aynı"), hit(12, "öteki")],
            std::slice::from_ref(&(12..14)),
        );
        let hidden: Vec<_> = g.hits.iter().map(|h| h.hidden).collect();
        assert_eq!(hidden, [false, false, true, true]);
        assert_eq!(g.live, 2);
    }

    #[test]
    fn history_is_walked_without_duplicates() {
        let mut f = FolderSearch::default();
        for p in ["a", "b", "a", "c"] {
            f.query.pattern = p.into();
            f.remember();
        }
        assert_eq!(f.history, ["b", "a", "c"]);
        let mut seen = vec![];
        while f.recall(true) {
            seen.push(f.query.pattern.clone());
        }
        assert_eq!(seen, ["a", "b"]);
        assert!(f.recall(false) && f.query.pattern == "a");
    }
}
