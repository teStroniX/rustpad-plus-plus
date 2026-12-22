//! Kolay erişim: klasörlenebilen dosya kısayolları.
//!
//! Klasörler yalnızca bu listede bulunur, dosyalar diskte yerinde kalır.
use crate::documents::path_key;
use crate::fsutil::{move_aside, write_atomic};
use crate::jobs::{Jobs, Msg};
use rp_text::FileStamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// İç içe en fazla klasör.
pub const MAX_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File(String),
    Folder {
        name: String,
        #[serde(default)]
        open: bool,
        #[serde(default)]
        items: Vec<Item>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    #[serde(flatten)]
    pub kind: Kind,
}

impl Item {
    fn new(kind: Kind) -> Self {
        Self {
            id: crate::documents::DocId::random().0,
            kind,
        }
    }
    fn items(&self) -> &[Item] {
        match &self.kind {
            Kind::Folder { items, .. } => items,
            Kind::File(_) => &[],
        }
    }
    fn depth(&self) -> usize {
        match &self.kind {
            Kind::Folder { items, .. } => 1 + items.iter().map(Item::depth).max().unwrap_or(0),
            Kind::File(_) => 0,
        }
    }
    fn contains(&self, id: u64) -> bool {
        self.id == id || self.items().iter().any(|i| i.contains(id))
    }
}

/// Taşınan öğenin bırakılacağı yer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Into(u64),
    Before(u64),
    After(u64),
    /// Listenin sonu.
    End,
}

pub struct Row {
    pub depth: usize,
    pub id: u64,
    /// İçinde bulunduğu klasör.
    pub parent: Option<u64>,
    pub name: String,
    /// Dosyaysa yolu.
    pub path: Option<PathBuf>,
    pub open: bool,
    pub empty: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileState {
    pub missing: bool,
    pub sealed: bool,
}

#[derive(Default)]
pub struct Quick {
    file: PathBuf,
    items: Vec<Item>,
    /// Listenin diskte en son görülen hali; başka bir pencere de değiştirebilir.
    seen: Option<FileStamp>,
    states: HashMap<PathBuf, FileState>,
    /// Adı düzenlenen klasör ve metni.
    pub rename: Option<(u64, String)>,
    /// Ad kutusu odağı bekliyor.
    pub focus: bool,
}

impl Quick {
    /// Bozuk liste silinmez, kenara alınır; hata olarak yeni yolu bildirilir.
    pub fn load(file: PathBuf) -> (Self, Option<io::Result<PathBuf>>) {
        let mut q = Self {
            file,
            ..Default::default()
        };
        let problem = q.refresh().err().map(|e| match e.kind() {
            ErrorKind::InvalidData => move_aside(&q.file),
            _ => Err(e),
        });
        (q, problem)
    }
    /// Dosya değiştiyse yeniden okur.
    pub fn refresh(&mut self) -> io::Result<()> {
        let now = match FileStamp::of(&self.file) {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if self.seen != Some(now) {
            let bytes = std::fs::read(&self.file)?;
            let items = serde_json::from_slice(&bytes);
            self.items = items.map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;
            self.seen = Some(now);
        }
        Ok(())
    }
    /// En güncel listeyi değiştirip yazar.
    fn edit<R>(&mut self, change: impl FnOnce(&mut Vec<Item>) -> R) -> io::Result<R> {
        self.refresh()?;
        let mut items = self.items.clone();
        let r = change(&mut items);
        if items != self.items {
            let json = serde_json::to_vec_pretty(&items).map_err(io::Error::other)?;
            write_atomic(&self.file, |w| w.write_all(&json))?;
            self.seen = FileStamp::of(&self.file).ok();
            self.items = items;
        }
        Ok(r)
    }

    /// Klasörde zaten bulunanlar yinelenmez. Eklenen sayısını döndürür.
    pub fn add(&mut self, paths: &[PathBuf], folder: Option<u64>) -> io::Result<usize> {
        self.edit(|items| {
            let to = open_folder(items, folder);
            let mut n = 0;
            for p in paths {
                let key = path_key(p);
                let same = |i: &Item| matches!(&i.kind, Kind::File(o) if path_key(Path::new(o)) == key);
                if !to.iter().any(same) {
                    to.push(Item::new(Kind::File(p.to_string_lossy().into_owned())));
                    n += 1;
                }
            }
            n
        })
    }
    /// Boş klasör ekler ve adını düzenlemeye açar.
    pub fn add_folder(&mut self, name: &str, parent: Option<u64>) -> io::Result<()> {
        let item = Item::new(Kind::Folder {
            name: name.to_owned(),
            open: true,
            items: vec![],
        });
        let id = item.id;
        let deep = parent.is_some_and(|p| self.depth_of(p) >= MAX_DEPTH);
        self.edit(|items| open_folder(items, parent.filter(|_| !deep)).push(item))?;
        self.rename = Some((id, name.to_owned()));
        self.focus = true;
        Ok(())
    }
    pub fn finish_rename(&mut self) -> io::Result<()> {
        let Some((id, text)) = self.rename.take() else {
            return Ok(());
        };
        let text = text.trim().to_owned();
        if text.is_empty() {
            return Ok(());
        }
        self.edit(|items| {
            if let Some(Kind::Folder { name, .. }) = find(items, id).map(|i| &mut i.kind) {
                *name = text;
            }
        })
    }
    pub fn toggle(&mut self, id: u64) -> io::Result<()> {
        self.edit(|items| {
            if let Some(Kind::Folder { open, .. }) = find(items, id).map(|i| &mut i.kind) {
                *open ^= true;
            }
        })
    }
    pub fn remove(&mut self, id: u64) -> io::Result<()> {
        self.edit(|items| drop(take(items, id)))
    }
    pub fn relocate(&mut self, id: u64, place: Place) -> io::Result<()> {
        let anchor = match place {
            Place::Into(a) | Place::Before(a) | Place::After(a) => Some(a),
            Place::End => None,
        };
        let own = self.get(id).is_none_or(|i| anchor.is_some_and(|a| i.contains(a)));
        let base = anchor.map_or(0, |a| {
            self.depth_of(a) - usize::from(!matches!(place, Place::Into(_)))
        });
        // Klasör kendi içine giremez.
        if own || base + self.get(id).map_or(0, Item::depth) > MAX_DEPTH {
            return Ok(());
        }
        self.edit(|items| {
            if anchor.is_some_and(|a| find(items, a).is_none()) {
                return;
            }
            let Some(item) = take(items, id) else { return };
            match place {
                Place::Into(a) => open_folder(items, Some(a)).push(item),
                Place::End => items.push(item),
                Place::Before(a) => insert(items, a, 0, item),
                Place::After(a) => insert(items, a, 1, item),
            }
        })
    }
    /// Dosyanın adı değişti (ör. şifrelendi).
    pub fn renamed(&mut self, old: &Path, new: &Path) -> io::Result<()> {
        fn walk(items: &mut [Item], old: &str, new: &str) {
            for i in items {
                match &mut i.kind {
                    Kind::File(p) if path_key(Path::new(p)) == old => *p = new.to_owned(),
                    Kind::File(_) => {}
                    Kind::Folder { items, .. } => walk(items, old, new),
                }
            }
        }
        self.edit(|items| walk(items, &path_key(old), &new.to_string_lossy()))
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Klasörün içinde öğe var mı?
    pub fn is_filled(&self, id: u64) -> bool {
        self.get(id).is_some_and(|i| !i.items().is_empty())
    }
    fn get(&self, id: u64) -> Option<&Item> {
        fn walk(items: &[Item], id: u64) -> Option<&Item> {
            let found = |i: &'_ Item| i.id == id;
            items
                .iter()
                .find(|i| found(i))
                .or_else(|| items.iter().find_map(|i| walk(i.items(), id)))
        }
        walk(&self.items, id)
    }
    /// Kökteki öğe 1'dir.
    fn depth_of(&self, id: u64) -> usize {
        fn walk(items: &[Item], id: u64, depth: usize) -> Option<usize> {
            let mut all = items.iter();
            all.find_map(|i| {
                if i.id == id {
                    Some(depth)
                } else {
                    walk(i.items(), id, depth + 1)
                }
            })
        }
        walk(&self.items, id, 1).unwrap_or(1)
    }
    pub fn rows(&self) -> Vec<Row> {
        fn walk(items: &[Item], depth: usize, parent: Option<u64>, out: &mut Vec<Row>) {
            for i in items {
                let (name, path, open) = match &i.kind {
                    Kind::File(p) => {
                        let path = PathBuf::from(p);
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                        (name.unwrap_or_else(|| p.clone()), Some(path), false)
                    }
                    Kind::Folder { name, open, .. } => (name.clone(), None, *open),
                };
                out.push(Row {
                    depth,
                    id: i.id,
                    parent,
                    name,
                    path,
                    open,
                    empty: i.items().is_empty(),
                });
                if open {
                    walk(i.items(), depth + 1, Some(i.id), out);
                }
            }
        }
        let mut out = vec![];
        walk(&self.items, 0, None, &mut out);
        out
    }

    pub fn state(&self, path: &Path) -> FileState {
        self.states.get(path).copied().unwrap_or_default()
    }
    /// Dosyaların durumuna arka planda bakar; ölü ağ yolu arayüzü kilitlemesin.
    pub fn check(&self, jobs: &Jobs) {
        fn walk(items: &[Item], out: &mut Vec<PathBuf>) {
            for i in items {
                match &i.kind {
                    Kind::File(p) => out.push(p.into()),
                    Kind::Folder { items, .. } => walk(items, out),
                }
            }
        }
        let mut paths = vec![];
        walk(&self.items, &mut paths);
        if paths.is_empty() {
            return;
        }
        let state = |p: &Path| match crate::vault::is_sealed_file(p) {
            Ok(sealed) => FileState {
                missing: false,
                sealed,
            },
            Err(e) => FileState {
                missing: e.kind() == ErrorKind::NotFound,
                sealed: false,
            },
        };
        jobs.spawn(
            move |_| {
                Msg::Quick(
                    paths
                        .into_iter()
                        .map(|p| {
                            let s = state(&p);
                            (p, s)
                        })
                        .collect(),
                )
            },
            || Msg::Quick(HashMap::new()),
        );
    }
    pub fn on_states(&mut self, states: HashMap<PathBuf, FileState>) {
        self.states = states;
    }
}

fn find(items: &mut [Item], id: u64) -> Option<&mut Item> {
    for i in items {
        if i.id == id {
            return Some(i);
        }
        if let Kind::Folder { items, .. } = &mut i.kind
            && let Some(f) = find(items, id)
        {
            return Some(f);
        }
    }
    None
}

/// Klasörü açar ve içini verir; bulunamazsa kök.
fn open_folder(items: &mut Vec<Item>, folder: Option<u64>) -> &mut Vec<Item> {
    let is_folder = |i: &mut Item| matches!(i.kind, Kind::Folder { .. });
    let Some(id) = folder.filter(|id| find(items, *id).is_some_and(is_folder)) else {
        return items;
    };
    match find(items, id).map(|i| &mut i.kind) {
        Some(Kind::Folder { open, items, .. }) => {
            *open = true;
            items
        }
        _ => unreachable!("klasör olduğu denetlendi"),
    }
}

fn take(items: &mut Vec<Item>, id: u64) -> Option<Item> {
    if let Some(n) = items.iter().position(|i| i.id == id) {
        return Some(items.remove(n));
    }
    items.iter_mut().find_map(|i| match &mut i.kind {
        Kind::Folder { items, .. } => take(items, id),
        Kind::File(_) => None,
    })
}

/// `anchor` öğesinin yanına koyar.
fn insert(items: &mut Vec<Item>, anchor: u64, after: usize, item: Item) {
    if let Some(n) = items.iter().position(|i| i.id == anchor) {
        items.insert(n + after, item);
        return;
    }
    let holder = items.iter_mut().find(|i| i.contains(anchor));
    if let Some(Kind::Folder { items, .. }) = holder.map(|i| &mut i.kind) {
        insert(items, anchor, after, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(q: &Quick) -> Vec<String> {
        let rows = q.rows();
        rows.iter().map(|r| "-".repeat(r.depth) + &r.name).collect()
    }
    fn id(q: &Quick, name: &str) -> u64 {
        q.rows().iter().find(|r| r.name == name).unwrap().id
    }
    fn folder(q: &mut Quick, name: &str, parent: Option<u64>) -> u64 {
        q.add_folder(name, parent).unwrap();
        q.finish_rename().unwrap();
        id(q, name)
    }

    #[test]
    fn folders_files_and_moves() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("quick.json");
        let (mut q, problem) = Quick::load(file.clone());
        assert!(problem.is_none() && q.is_empty());
        let work = folder(&mut q, "İş", None);
        let sql = folder(&mut q, "SQL", Some(work));
        assert_eq!(
            q.add(&["C:/x/a.sql".into(), "C:/x/b.sql".into()], Some(sql))
                .unwrap(),
            2
        );
        assert_eq!(
            q.add(&["c:/X/A.sql".into()], Some(sql)).unwrap(),
            usize::from(!cfg!(windows))
        );
        q.add(&["C:/n.md".into()], None).unwrap();
        assert_eq!(names(&q)[..4], ["İş", "-SQL", "--a.sql", "--b.sql"]);
        // Klasör kendi içine taşınamaz.
        q.relocate(work, Place::Into(sql)).unwrap();
        q.relocate(work, Place::Before(id(&q, "a.sql"))).unwrap();
        assert_eq!(names(&q)[0], "İş");
        q.relocate(id(&q, "n.md"), Place::Before(id(&q, "b.sql")))
            .unwrap();
        q.relocate(id(&q, "a.sql"), Place::End).unwrap();
        q.relocate(sql, Place::After(work)).unwrap();
        assert_eq!(names(&q)[..4], ["İş", "SQL", "-n.md", "-b.sql"]);
        assert_eq!(names(&q).last().unwrap(), "a.sql");
        q.renamed(Path::new("C:/n.md"), Path::new("C:/n.md.age")).unwrap();
        q.toggle(work).unwrap();
        // Yeniden açılınca aynısı gelir.
        let (again, _) = Quick::load(file);
        assert_eq!(names(&again), names(&q));
        assert_eq!(names(&q)[2], "-n.md.age");
        q.remove(sql).unwrap();
        assert_eq!(names(&q), ["İş", "a.sql"]);
    }

    #[test]
    fn two_windows_and_a_corrupt_list() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("quick.json");
        let (mut a, _) = Quick::load(file.clone());
        let (mut b, _) = Quick::load(file.clone());
        a.add(&["C:/a".into()], None).unwrap();
        b.add(&["C:/bb".into()], None).unwrap();
        a.add(&["C:/ccc".into()], None).unwrap();
        assert_eq!(names(&a), ["a", "bb", "ccc"]);
        std::fs::write(&file, "{bozuk").unwrap();
        // Çalışırken bozulan liste ezilmez.
        assert!(a.add(&["C:/d".into()], None).is_err());
        let (q, problem) = Quick::load(file.clone());
        assert!(q.is_empty() && !file.exists());
        assert_eq!(std::fs::read(problem.unwrap().unwrap()).unwrap(), b"{bozuk");
    }

    #[test]
    fn depth_is_limited() {
        let dir = tempfile::tempdir().unwrap();
        let (mut q, _) = Quick::load(dir.path().join("q.json"));
        let mut last = None;
        for n in 0..MAX_DEPTH + 3 {
            let f = folder(&mut q, &format!("k{n}"), last);
            last = last.filter(|l| q.depth_of(*l) == MAX_DEPTH).or(Some(f));
        }
        assert!(q.rows().iter().all(|r| r.depth < MAX_DEPTH));
    }
}
