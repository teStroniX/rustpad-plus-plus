//! Dosyaya hızlı geçiş: açık klasördeki dosyaların adla aranması.
use crate::app::App;
use crate::documents::{Goto, path_key};
use crate::fuzzy;
use crate::jobs::Msg;
use crate::pick::{Item, Pick, PickAction, PickKind};
use rp_search::Cancel;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Bundan çok dosya listelenmez.
const MAX_FILES: usize = 500_000;
/// Gösterilen en çok sonuç.
const SHOWN: usize = 200;
/// Bu kadar dosyada bir iş parçacığı.
const PER_THREAD: usize = 4000;

/// Köke göreli, `/` ayraçlı yol.
pub struct FileItem {
    path: String,
    name: usize,
}

impl FileItem {
    fn new(root: &Path, p: &Path) -> Option<Self> {
        let path = p.strip_prefix(root).ok()?.to_str()?;
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        };
        let name = path.rfind('/').map_or(0, |i| i + 1);
        Some(Self { path, name })
    }
}

#[derive(Default)]
pub struct Files {
    root: Option<PathBuf>,
    list: Arc<Vec<FileItem>>,
    id: u64,
    pub loading: bool,
    cancel: Cancel,
}

pub struct Listed {
    id: u64,
    files: Vec<FileItem>,
    /// Sıralı tam liste; değilse gelen ilk dosyalar.
    done: bool,
}

/// Listenin kaynağı; her tuşta en iyi eşleşenler buradan alınır.
pub struct Source {
    root: PathBuf,
    list: Arc<Vec<FileItem>>,
    recent: Vec<PathBuf>,
}

/// `ad:12:3` yazımını ayırır; satır ve sütun 1 tabanlıdır.
fn split_position(q: &str) -> (&str, Option<(usize, usize)>) {
    let q = q.trim();
    let number = |s: &str| s.parse::<usize>().ok().filter(|n| *n > 0);
    // Yazılmakta olan `ad:` ve `ad:12:` da adı arar.
    let open = q.strip_suffix(':').unwrap_or(q);
    let Some((head, last)) = open.rsplit_once(':') else {
        return (open, None);
    };
    let Some(last) = number(last) else {
        return (q, None);
    };
    match head.rsplit_once(':').and_then(|(h, l)| Some((h, number(l)?))) {
        Some((h, line)) => (h, Some((line, last))),
        None => (head, Some((last, 1))),
    }
}

/// Dosya adı yoldan öndedir; `/` içeren sorgu yalnızca yolda aranır.
fn score(q: &str, f: &str, name: usize) -> Option<i32> {
    let path = fuzzy::score(q, f)?;
    if q.contains('/') {
        return Some(path);
    }
    let own = fuzzy::score(q, &f[name..]).map(|s| s + 60);
    Some(own.unwrap_or(path).max(path))
}

impl Source {
    fn item(name: &str, dir: &str, path: PathBuf, at: Option<(usize, usize)>) -> Item {
        let at = at.map(|(l, c)| Goto::Column(l - 1, c - 1));
        Item::new(name.to_owned(), PickAction::OpenAt(path, at)).detail(dir.to_owned())
    }

    pub fn find(&self, query: &str) -> Vec<Item> {
        let (q, at) = split_position(query);
        let q = &q.replace('\\', "/");
        let mut seen = HashSet::new();
        let mut found: Vec<(i32, usize, Item)> = vec![];
        for (i, p) in self.recent.iter().enumerate() {
            let rel = FileItem::new(&self.root, p);
            let full = p.to_string_lossy().replace('\\', "/");
            let path = rel.as_ref().map_or(&*full, |r| &r.path);
            let name = path.rfind('/').map_or(0, |i| i + 1);
            // Son kullanılanlar eşit eşleşmede öne geçer.
            if let Some(s) = score(q, path, name) {
                seen.insert(path_key(p));
                let dir = path[..name].trim_end_matches('/');
                let item = Self::item(&path[name..], dir, p.clone(), at);
                found.push((-(s + 25), i, item));
            }
        }
        let from = found.len();
        for (s, i) in self.best(q) {
            let f = &self.list[i];
            // Ayraçlar sistemin ayracı olsun; başlıkta ve son dosyalarda bu yol görünür.
            let path = self.root.join(f.path.replace('/', std::path::MAIN_SEPARATOR_STR));
            if seen.contains(&path_key(&path)) {
                continue;
            }
            let dir = f.path[..f.name].trim_end_matches('/');
            found.push((
                -s,
                from + f.path.len(),
                Self::item(&f.path[f.name..], dir, path, at),
            ));
        }
        if !q.is_empty() {
            found.sort_by_key(|f| (f.0, f.1));
        }
        found.truncate(SHOWN);
        found.into_iter().map(|f| f.2).collect()
    }

    /// En iyi eşleşen dosyaların puanı ve sırası.
    fn best(&self, q: &str) -> Vec<(i32, usize)> {
        if q.is_empty() {
            return (0..self.list.len().min(SHOWN)).map(|i| (0, i)).collect();
        }
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        let threads = self.list.len().div_ceil(PER_THREAD).clamp(1, cores);
        let size = self.list.len().div_ceil(threads).max(1);
        let one = |k: usize, part: &[FileItem]| {
            let hit = |(i, f): (usize, &FileItem)| Some((score(q, &f.path, f.name)?, k * size + i));
            let mut all: Vec<_> = part.iter().enumerate().filter_map(hit).collect();
            let order = |x: &(i32, usize)| (-x.0, self.list[x.1].path.len(), x.1);
            if all.len() > SHOWN {
                all.select_nth_unstable_by_key(SHOWN, order);
                all.truncate(SHOWN);
            }
            all
        };
        if threads == 1 {
            return one(0, &self.list);
        }
        std::thread::scope(|s| {
            let parts = self.list.chunks(size).enumerate();
            let jobs: Vec<_> = parts.map(|(k, p)| s.spawn(move || one(k, p))).collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap_or_default())
                .collect()
        })
    }
}

impl App {
    /// Klasördeki dosyaların listesini açar; liste arkada yenilenir.
    pub fn open_files(&mut self) {
        let root = self.tree.root.clone().unwrap_or_default();
        if self.files.root.as_ref() != Some(&root) {
            self.files.list = Arc::default();
            self.files.root = Some(root.clone());
        }
        let active = self.active_path().map(|p| path_key(&p));
        let tabs = self.ws.panes.iter().flat_map(|p| &p.tabs);
        let open = tabs.filter_map(|t| self.ws.docs.get(&t.doc)?.path.clone());
        let mut seen: HashSet<String> = active.into_iter().collect();
        let recent = self.state.recent.iter().map(PathBuf::from).chain(open);
        let source = Source {
            recent: recent.filter(|p| seen.insert(path_key(p))).collect(),
            list: self.files.list.clone(),
            root: root.clone(),
        };
        self.pick = Some(Pick::files(source));
        self.files.cancel.cancel();
        if root.as_os_str().is_empty() {
            return;
        }
        let f = &mut self.files;
        f.id += 1;
        f.loading = true;
        f.cancel = Cancel::default();
        let (id, cancel, first) = (f.id, f.cancel.clone(), f.list.is_empty());
        let gitignore = self.settings.search_respects_gitignore;
        let listed = move |files, done| Msg::Files(Listed { id, files, done });
        self.jobs.spawn(
            move |jobs| {
                let all = Mutex::new(vec![]);
                let sink = |paths: Vec<PathBuf>| {
                    let new = || paths.iter().filter_map(|p| FileItem::new(&root, p));
                    let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
                    all.extend(new());
                    if all.len() >= MAX_FILES {
                        cancel.cancel();
                    }
                    drop(all);
                    if first {
                        jobs.send(listed(new().collect(), false));
                    }
                };
                // Klasör okunamıyorsa son kullanılanlar yine listelenir.
                let _ = rp_search::list_files(&root, gitignore, &cancel, &sink);
                let mut all = all.into_inner().unwrap_or_else(PoisonError::into_inner);
                all.sort_unstable_by(|a, b| a.path.cmp(&b.path));
                listed(all, true)
            },
            move || listed(vec![], true),
        );
    }

    pub fn on_files(&mut self, m: Listed) {
        let f = &mut self.files;
        if m.id != f.id {
            return;
        }
        if m.done {
            (f.loading, f.list) = (false, Arc::new(m.files));
        } else if let Some(list) = {
            // Kaynaktaki kopya bırakılınca liste yerinde büyür.
            if let Some(s) = self.pick.as_mut().and_then(|p| p.source.as_mut()) {
                s.list = Arc::default();
            }
            Arc::get_mut(&mut f.list)
        } {
            list.extend(m.files);
        }
        if let Some(p) = &mut self.pick
            && let Some(s) = &mut p.source
        {
            s.list = f.list.clone();
            p.refresh();
        }
    }

    /// Dosya listesinde `@` bölümlere, `>` komutlara geçirir.
    pub fn switch_pick(&mut self, pick: &Pick) -> bool {
        if pick.kind != PickKind::Files {
            return false;
        }
        if let Some(q) = pick.query.strip_prefix('@') {
            self.open_symbols();
            self.fill_pick(q);
        } else if let Some(q) = pick.query.strip_prefix('>') {
            self.open_pick(PickKind::Commands);
            self.fill_pick(q);
        } else {
            return false;
        }
        true
    }

    fn fill_pick(&mut self, q: &str) {
        if let Some(p) = &mut self.pick {
            p.query = q.to_owned();
            p.filter();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(files: &[&str], recent: &[&str]) -> Source {
        let root = PathBuf::from(if cfg!(windows) { "C:/k" } else { "/k" });
        let item = |f: &&str| FileItem::new(&root, &root.join(f)).unwrap();
        Source {
            list: Arc::new(files.iter().map(item).collect()),
            recent: recent.iter().map(|r| root.join(r)).collect(),
            root,
        }
    }
    fn names(s: &Source, q: &str) -> Vec<String> {
        let name = |i: Item| format!("{}|{}", i.label, i.detail);
        s.find(q).into_iter().map(name).collect()
    }

    #[test]
    fn positions_are_split_from_the_name() {
        assert_eq!(split_position("a.rs"), ("a.rs", None));
        assert_eq!(split_position("a.rs:"), ("a.rs", None));
        assert_eq!(split_position("a.rs:12"), ("a.rs", Some((12, 1))));
        assert_eq!(split_position("a.rs:12:"), ("a.rs", Some((12, 1))));
        assert_eq!(split_position("a.rs:12:3"), ("a.rs", Some((12, 3))));
        assert_eq!(split_position("a:b"), ("a:b", None));
        assert_eq!(split_position("a:0"), ("a:0", None));
    }

    #[test]
    fn names_come_before_paths_and_recent_files_first() {
        let s = source(
            &["app/ui/list.rs", "docs/app.md", "src/main.rs", "src/app.rs"],
            &["src/main.rs", "../dış/app.txt"],
        );
        assert_eq!(names(&s, "app.rs")[0], "app.rs|src");
        assert_eq!(names(&s, "ui/l"), ["list.rs|app/ui"]);
        assert_eq!(names(&s, "ui\\l"), ["list.rs|app/ui"]);
        // Boş sorguda önce son kullanılanlar; aynı dosya bir kez geçer.
        let all = names(&s, "");
        assert_eq!((&*all[0], all.len()), ("main.rs|src", 5));
        assert!(names(&s, "yok").is_empty());
    }

    #[test]
    fn large_folders_give_the_same_best_match() {
        let many: Vec<String> = (0..30_000).map(|i| format!("d{}/file{i}.txt", i % 97)).collect();
        let mut list: Vec<&str> = many.iter().map(|s| &**s).collect();
        list.push("z/hedef.txt");
        let s = source(&list, &[]);
        assert_eq!(names(&s, "hedef"), ["hedef.txt|z"]);
        assert_eq!(names(&s, "file29999")[0], "file29999.txt|d26");
        assert_eq!(names(&s, "f").len(), SHOWN);
    }
}
