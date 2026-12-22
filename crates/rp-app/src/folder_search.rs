//! Klasörde arama: sonuçlar bulundukça akar.
use crate::i18n::Lang;
use crate::jobs::{Fault, Jobs, Msg};
use rp_search::{Cancel, FolderHit, FolderQuery, Query};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const MAX_HITS: usize = 50_000;

pub struct FolderMsg {
    pub id: u64,
    pub hits: Vec<FolderHit>,
    /// Bittiyse hata metni ya da `None`.
    pub done: Option<Option<FolderError>>,
}

pub enum FolderError {
    Search(rp_search::SearchError),
    Fault(Fault),
}

impl FolderError {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Self::Search(e) => e.to_string(),
            Self::Fault(f) => f.text(lang),
        }
    }
}

pub struct Group {
    pub path: PathBuf,
    pub hits: Vec<FolderHit>,
    pub collapsed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    File(usize),
    Hit(usize, usize),
}

#[derive(Default)]
pub struct FolderSearch {
    pub open: bool,
    pub focus: bool,
    pub root: String,
    pub query: Query,
    pub globs: String,
    pub running: bool,
    pub searched: bool,
    pub truncated: bool,
    pub error: Option<FolderError>,
    pub groups: Vec<Group>,
    pub total: usize,
    pub rows: Vec<Row>,
    index: HashMap<PathBuf, usize>,
    id: u64,
    cancel: Cancel,
}

impl FolderSearch {
    pub fn stop(&mut self) {
        self.cancel.cancel();
        self.running = false;
    }
    pub fn start(&mut self, jobs: &Jobs, respect_gitignore: bool) {
        self.stop();
        self.id += 1;
        self.cancel = Cancel::default();
        self.groups.clear();
        self.index.clear();
        self.rows.clear();
        self.total = 0;
        self.truncated = false;
        self.error = None;
        if self.query.pattern.is_empty() || self.root.trim().is_empty() {
            return;
        }
        self.running = true;
        self.searched = true;
        let q = FolderQuery {
            root: PathBuf::from(self.root.trim()),
            query: self.query.clone(),
            globs: self.globs.clone(),
            respect_gitignore,
        };
        let (id, cancel) = (self.id, self.cancel.clone());
        jobs.spawn(
            move |jobs| {
                let batch = Mutex::new((Vec::new(), Instant::now()));
                let count = AtomicUsize::new(0);
                let sink = |hit: FolderHit| {
                    if count.fetch_add(1, Ordering::Relaxed) > MAX_HITS {
                        cancel.cancel();
                        return;
                    }
                    let Ok(mut b) = batch.lock() else { return };
                    b.0.push(hit);
                    if b.0.len() >= 1000 || b.1.elapsed() > Duration::from_millis(60) {
                        b.1 = Instant::now();
                        jobs.send(Msg::Folder(FolderMsg {
                            id,
                            hits: std::mem::take(&mut b.0),
                            done: None,
                        }));
                    }
                };
                // Klasör okunamıyorsa sistemin kendi hata metni gösterilir.
                let error = match std::fs::read_dir(&q.root) {
                    Ok(_) => rp_search::search_folder(&q, &cancel, &sink)
                        .err()
                        .map(FolderError::Search),
                    Err(e) => Some(FolderError::Fault(Fault::Io(e))),
                };
                Msg::Folder(FolderMsg {
                    id,
                    hits: batch.into_inner().map(|b| b.0).unwrap_or_default(),
                    done: Some(error),
                })
            },
            move || {
                Msg::Folder(FolderMsg {
                    id,
                    hits: vec![],
                    done: Some(Some(FolderError::Fault(Fault::Panic))),
                })
            },
        );
    }
    pub fn on_msg(&mut self, msg: FolderMsg) {
        if msg.id != self.id {
            return;
        }
        for hit in msg.hits {
            if self.total == MAX_HITS {
                self.truncated = true;
                break;
            }
            self.total += 1;
            let g = *self.index.entry(hit.path.clone()).or_insert_with(|| {
                self.groups.push(Group {
                    path: hit.path.clone(),
                    hits: vec![],
                    collapsed: false,
                });
                self.groups.len() - 1
            });
            // Paralel taramada satırlar karışık gelebilir.
            let hits = &mut self.groups[g].hits;
            let at = hits.partition_point(|h| h.range.start <= hit.range.start);
            hits.insert(at, hit);
        }
        if let Some(error) = msg.done {
            self.running = false;
            self.error = error;
        }
        self.layout();
    }
    pub fn layout(&mut self) {
        self.rows.clear();
        for (g, group) in self.groups.iter().enumerate() {
            self.rows.push(Row::File(g));
            if !group.collapsed {
                self.rows.extend((0..group.hits.len()).map(|h| Row::Hit(g, h)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str, start: usize) -> FolderHit {
        FolderHit {
            path: path.into(),
            line: start,
            text: "x".into(),
            highlight: 0..1,
            range: start..start + 1,
        }
    }

    #[test]
    fn groups_interleaved_hits_and_ignores_old_search() {
        let mut f = FolderSearch {
            id: 2,
            running: true,
            ..Default::default()
        };
        let msg = |id, hits, done| FolderMsg { id, hits, done };
        f.on_msg(msg(1, vec![hit("eski", 0)], None));
        assert_eq!(f.total, 0);
        f.on_msg(msg(2, vec![hit("a", 5), hit("b", 1), hit("a", 2)], None));
        assert!(f.running);
        f.on_msg(msg(2, vec![], Some(None)));
        assert!(!f.running && f.error.is_none());
        assert_eq!(
            f.groups[0].hits.iter().map(|h| h.range.start).collect::<Vec<_>>(),
            [2, 5]
        );
        assert_eq!(
            f.rows,
            [
                Row::File(0),
                Row::Hit(0, 0),
                Row::Hit(0, 1),
                Row::File(1),
                Row::Hit(1, 0)
            ]
        );
        f.groups[0].collapsed = true;
        f.layout();
        assert_eq!(f.rows.len(), 3);
    }
}
