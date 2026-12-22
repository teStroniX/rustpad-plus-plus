//! Klasör ağacı modeli; alt klasörler açıldıkça arka planda okunur.
use crate::jobs::{Jobs, Msg};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Tek klasörde gösterilecek en fazla öğe.
const MAX_ENTRIES: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

pub struct DirMsg {
    pub dir: PathBuf,
    pub result: Result<Vec<Entry>, String>,
}

pub struct TreeRow {
    pub depth: usize,
    pub entry: Entry,
    pub expanded: bool,
}

#[derive(Default)]
pub struct Tree {
    pub root: Option<PathBuf>,
    expanded: HashSet<PathBuf>,
    dirs: HashMap<PathBuf, Result<Vec<Entry>, String>>,
    pending: HashSet<PathBuf>,
}

impl Tree {
    pub fn set_root(&mut self, root: Option<PathBuf>, jobs: &Jobs) {
        *self = Self {
            root: root.clone(),
            ..Default::default()
        };
        if let Some(r) = root {
            self.request(&r, jobs);
        }
    }
    pub fn toggle(&mut self, dir: &Path, jobs: &Jobs) {
        if !self.expanded.remove(dir) {
            self.expanded.insert(dir.to_path_buf());
            self.request(dir, jobs);
        }
    }
    /// Açık klasörleri yeniden okur; eski liste sonuç gelene dek görünür.
    pub fn refresh(&mut self, jobs: &Jobs) {
        let dirs: Vec<_> = self.root.iter().chain(&self.expanded).cloned().collect();
        for d in dirs {
            self.request(&d, jobs);
        }
    }
    fn request(&mut self, dir: &Path, jobs: &Jobs) {
        if !self.pending.insert(dir.to_path_buf()) {
            return;
        }
        let (d, d2) = (dir.to_path_buf(), dir.to_path_buf());
        jobs.spawn(
            move |_| {
                Msg::Dir(DirMsg {
                    result: read_dir(&d).map_err(|e| e.to_string()),
                    dir: d,
                })
            },
            move || {
                Msg::Dir(DirMsg {
                    dir: d2,
                    result: Err(crate::jobs::PANIC.into()),
                })
            },
        );
    }
    pub fn on_msg(&mut self, m: DirMsg) {
        // Kök değiştiyse geç gelen sonuç atılır.
        if self.pending.remove(&m.dir) {
            self.dirs.insert(m.dir, m.result);
        }
    }
    pub fn error(&self) -> Option<&str> {
        self.dirs
            .get(self.root.as_ref()?)?
            .as_ref()
            .err()
            .map(String::as_str)
    }
    pub fn is_loading(&self) -> bool {
        self.root.as_ref().is_some_and(|r| !self.dirs.contains_key(r))
    }
    pub fn rows(&self) -> Vec<TreeRow> {
        let mut out = vec![];
        if let Some(r) = &self.root {
            self.collect(r, 0, &mut out);
        }
        out
    }
    fn collect(&self, dir: &Path, depth: usize, out: &mut Vec<TreeRow>) {
        let Some(Ok(entries)) = self.dirs.get(dir) else {
            return;
        };
        for e in entries {
            let expanded = e.is_dir && self.expanded.contains(&e.path);
            out.push(TreeRow {
                depth,
                entry: e.clone(),
                expanded,
            });
            if expanded {
                self.collect(&e.path, depth + 1, out);
            }
        }
    }
}

/// Önce klasörler, sonra dosyalar; ada göre.
fn read_dir(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut v: Vec<Entry> = std::fs::read_dir(dir)?
        .flatten()
        .take(MAX_ENTRIES)
        .map(|e| Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            is_dir: e.path().is_dir(),
            path: e.path(),
        })
        .collect();
    v.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        std::fs::create_dir(root.join("z")).unwrap();
        std::fs::write(root.join("z").join("ic.txt"), "").unwrap();
        std::fs::write(root.join("a.txt"), "").unwrap();
        let (jobs, rx) = Jobs::new(egui::Context::default());
        let mut t = Tree::default();
        let pump = |t: &mut Tree| {
            let Msg::Dir(m) = rx.recv().unwrap() else { panic!() };
            t.on_msg(m);
        };
        let names = |t: &Tree| {
            t.rows()
                .iter()
                .map(|r| (r.depth, r.entry.name.clone()))
                .collect::<Vec<_>>()
        };
        t.set_root(Some(root.clone()), &jobs);
        assert!(t.is_loading());
        pump(&mut t);
        assert_eq!(names(&t), [(0, "z".into()), (0, "a.txt".into())]);
        t.toggle(&root.join("z"), &jobs);
        pump(&mut t);
        assert_eq!(names(&t)[1], (1, "ic.txt".into()));
        t.toggle(&root.join("z"), &jobs);
        assert_eq!(t.rows().len(), 2);
    }
}
