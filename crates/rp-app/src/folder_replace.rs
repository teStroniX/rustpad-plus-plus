//! Klasör araması sonuçlarında değiştirme.
//!
//! Açık belgeler editörde değişir ve temizse kaydedilir; ötekiler diskte değişir. Aramadan sonra
//! değişmiş dosyaya dokunulmaz. Son değiştirme bir bütün olarak geri alınabilir.
use crate::app::App;
use crate::documents::{DocId, DocKey};
use crate::folder_search::MAX_HITS;
use crate::i18n::{T, fill, number};
use crate::jobs::Msg;
use crate::prompts::Prompt;
use eframe::Frame;
use rp_editor::Command;
use rp_search::{Cancel, FileHits, Matcher, Replacement, Replacements};
use rp_text::{FileError, FileStamp, Selection, Snapshot};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Geri alma için bellekte tutulan en fazla eski içerik.
const MAX_KEPT: usize = 256 << 20;
/// Bundan büyük dosya belleğe okunmaz, dolayısıyla geri de alınamaz.
const MAX_FILE: u64 = 64 << 20;
const WORKERS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    All,
    File(usize),
    Hit(usize, usize),
}

struct OnDisk {
    key: String,
    path: Arc<Path>,
    stamp: FileStamp,
    ranges: Vec<Range<usize>>,
    /// Listeden çıkarılmış eşleşmeler; değişmezler ve gizli kalırlar.
    hidden: Vec<Range<usize>>,
}

struct InEditor {
    key: String,
    doc: DocKey,
    text: Snapshot,
    ranges: Vec<Range<usize>>,
    hidden: Vec<Range<usize>>,
    positions: Vec<usize>,
}

pub struct Written {
    count: usize,
    /// Dosyanın eski içeriği; geri almak için.
    before: Option<Vec<u8>>,
    /// Yeni içerikteki eşleşmeler; damgası da yenidir.
    found: FileHits,
    places: Vec<Range<usize>>,
}

pub enum Refused {
    /// Aramadan sonra değişmiş.
    Changed,
    /// Yazmak, dokunulmayan baytları da değiştirirdi.
    Lossy,
    File(FileError),
}

pub struct Edited {
    key: String,
    doc: DocKey,
    positions: Vec<usize>,
    done: Replacements,
    places: Vec<Range<usize>>,
}

pub enum ReplaceMsg {
    Done {
        id: u64,
        files: Vec<(String, Arc<Path>, Result<Written, Refused>)>,
        docs: Vec<Edited>,
        /// Değiştirme başlamadan elenen dosyalar.
        changed: usize,
    },
    /// Geri alınamayan dosya sayısı.
    Undone(usize),
    Failed,
}

/// Son değiştirmeyi geri almak için gerekenler.
pub struct Undo {
    files: Vec<(Arc<Path>, Vec<u8>, FileStamp)>,
    docs: Vec<Reverted>,
}

struct Reverted {
    id: DocId,
    generation: u32,
    /// Değiştirmeden önceki ve sonraki sürüm.
    before: u64,
    after: u64,
    saved: bool,
}

/// Değiştirir; yeni metinlerin ve gizli eşleşmelerin yeni yerlerini de verir.
fn replace(
    m: &Matcher,
    s: &Snapshot,
    ranges: &[Range<usize>],
    hidden: &[Range<usize>],
    with: &Replacement,
    positions: &[usize],
) -> Option<(Replacements, Vec<Range<usize>>)> {
    let starts = positions.iter().copied().chain(hidden.iter().map(|h| h.start));
    let starts: Vec<_> = starts.collect();
    let (mut done, mut places) = m.replace_ranges(s, ranges, with, &starts, &Cancel::default())?;
    let moved = done.positions.split_off(positions.len());
    places.extend(moved.iter().zip(hidden).map(|(at, h)| *at..at + h.len()));
    places.sort_by_key(|r| r.start);
    Some((done, places))
}

fn write(f: &OnDisk, m: &Matcher, with: &Replacement) -> Result<Written, Refused> {
    let fail = |e: std::io::Error| Refused::File(e.into());
    if FileStamp::of(&f.path).map_err(fail)? != f.stamp {
        return Err(Refused::Changed);
    }
    let (loaded, before) = if f.stamp.len <= MAX_FILE {
        let bytes = std::fs::read(&f.path).map_err(fail)?;
        let loaded = rp_text::open_bytes(bytes.clone(), f.stamp, None).map_err(Refused::File)?;
        (loaded, Some(bytes))
    } else {
        (rp_text::open(&f.path, None).map_err(Refused::File)?, None)
    };
    if loaded.lossy {
        return Err(Refused::Lossy);
    }
    let mut buffer = loaded.buffer;
    while !buffer.snapshot().index_ready() {
        std::thread::sleep(Duration::from_millis(2));
    }
    let s = buffer.snapshot();
    let bad = f.ranges.last().is_some_and(|r| r.end > s.len());
    let done = replace(m, &s, &f.ranges, &f.hidden, with, &[]);
    let (done, places) = done.filter(|_| !bad).ok_or(Refused::Changed)?;
    buffer
        .edit(&done.edits, &[], &[], false)
        .map_err(|_| Refused::Changed)?;
    let s = buffer.snapshot();
    let stamp = rp_text::save_checked(&s, &f.path, &loaded.format, Some(f.stamp)).map_err(|e| match e {
        FileError::Changed => Refused::Changed,
        e => Refused::File(e),
    })?;
    let mut found = rp_search::search_file(m, &f.path, Some(&s), MAX_HITS);
    found.stamp = Some(stamp);
    Ok(Written {
        count: done.count,
        before,
        found,
        places,
    })
}

/// İşleri birkaç iş parçacığına dağıtır; sonuçlar verildikleri sıradadır.
fn parallel<A: Sync, B: Send>(items: &[A], work: impl Fn(&A) -> B + Sync) -> Vec<B> {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut out = vec![];
        while let Some((i, a)) = {
            let i = next.fetch_add(1, Ordering::Relaxed);
            items.get(i).map(|a| (i, a))
        } {
            out.push((i, work(a)));
        }
        out
    };
    let mut all: Vec<(usize, B)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..WORKERS.min(items.len())).map(|_| s.spawn(run)).collect();
        let done = threads.into_iter().map(|t| t.join());
        // Çöken iş parçacığı bütün işi çökertir; çağıran bunu bildirir.
        done.flat_map(|r| r.unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

impl App {
    /// Belgeyi geçici olarak etkin yapıp `f`yi çalıştırır; görünen sekmeler değişmez.
    fn with_doc<R>(&mut self, id: DocId, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let focused = self.ws.focused;
        let active: Vec<_> = self.ws.panes.iter().map(|p| p.active).collect();
        let r = self.ws.focus(id).then(|| f(self));
        self.ws.focused = focused;
        for (p, a) in self.ws.panes.iter_mut().zip(active) {
            p.active = a;
        }
        r
    }

    pub fn can_replace_in_folder(&self) -> bool {
        let f = &self.folder;
        // Sorgu değiştiyse listedeki sonuçlar eskidir.
        f.total > 0 && !f.running && !f.replacing && f.due.is_none() && f.matcher.is_some()
    }

    /// Hepsini değiştirmeden önce sorar.
    pub fn ask_folder_replace(&mut self) {
        if self.can_replace_in_folder() {
            self.prompts.push_back(Prompt::ReplaceInFolder);
        }
    }

    pub fn replace_in_folder(&mut self, what: What) {
        if !self.can_replace_in_folder() {
            return;
        }
        let Some(m) = self.folder.matcher.clone() else {
            return;
        };
        let (mut disk, mut docs, mut changed) = (vec![], vec![], 0);
        let groups: Vec<usize> = match what {
            What::All => (0..self.folder.groups.len()).collect(),
            What::File(g) | What::Hit(g, _) => vec![g],
        };
        for g in groups {
            let g = &self.folder.groups[g];
            let chosen = g.hits.iter().enumerate().filter(|(i, h)| match what {
                What::Hit(_, only) => *i == only,
                _ => !h.hidden,
            });
            let ranges: Vec<_> = chosen.map(|(_, h)| h.hit.range.clone()).collect();
            if ranges.is_empty() {
                continue;
            }
            let hidden = g.hits.iter().filter(|h| h.hidden);
            let hidden = hidden.map(|h| h.hit.range.clone()).collect();
            let (key, path) = (g.key.clone(), g.path.clone());
            let (doc, stamp) = (g.doc, g.stamp);
            match (self.ws.find_path(&path), doc, stamp) {
                (Some(id), Some(doc), _) => {
                    let ready = self.with_doc(id, |a| {
                        let d = a.ws.active_doc()?;
                        let fits = d.key() == doc && !a.is_read_only();
                        let text = d.buffer.snapshot();
                        fits.then(|| (text, a.places().map(|p| p.positions()).unwrap_or_default()))
                    });
                    match ready.flatten() {
                        Some((text, positions)) => docs.push(InEditor {
                            key,
                            doc,
                            text,
                            ranges,
                            hidden,
                            positions,
                        }),
                        None => changed += 1,
                    }
                }
                (None, None, Some(stamp)) => disk.push(OnDisk {
                    key,
                    path,
                    stamp,
                    ranges,
                    hidden,
                }),
                _ => changed += 1,
            }
        }
        self.folder.replacing = true;
        let (id, with) = (self.folder.id, self.folder.replacement.clone());
        self.jobs.spawn(
            move |_| {
                let docs = docs.into_iter().filter_map(|d| {
                    let (done, places) = replace(&m, &d.text, &d.ranges, &d.hidden, &with, &d.positions)?;
                    Some(Edited {
                        key: d.key,
                        doc: d.doc,
                        positions: d.positions,
                        done,
                        places,
                    })
                });
                let docs = docs.collect();
                let written = parallel(&disk, |f| write(f, &m, &with));
                let files = disk.into_iter().zip(written);
                Msg::FolderReplace(ReplaceMsg::Done {
                    id,
                    files: files.map(|(f, r)| (f.key, f.path, r)).collect(),
                    docs,
                    changed,
                })
            },
            || Msg::FolderReplace(ReplaceMsg::Failed),
        );
    }

    pub fn on_folder_replace(&mut self, m: ReplaceMsg, frame: &Frame) {
        self.folder.replacing = false;
        let (id, files, docs, mut changed) = match m {
            ReplaceMsg::Done {
                id,
                files,
                docs,
                changed,
            } => (id, files, docs, changed),
            ReplaceMsg::Undone(failed) => {
                let text = if failed == 0 {
                    self.t(T::FolderUndone).to_owned()
                } else {
                    fill(self.t(T::FolderUndoFailed), &[&number(failed)])
                };
                if failed == 0 {
                    self.toasts.info(text);
                } else {
                    self.toasts.error(text);
                }
                return self.start_folder_search();
            }
            ReplaceMsg::Failed => {
                self.toasts.error(self.lang.t(T::InternalError));
                return self.start_folder_search();
            }
        };
        let same = id == self.folder.id;
        let mut undo = Undo {
            files: vec![],
            docs: vec![],
        };
        let (mut count, mut touched, mut kept, mut lost) = (0, 0, 0, false);
        let mut problem = None;
        let mut lossy = 0;
        for (key, path, r) in files {
            match r {
                Ok(w) => {
                    count += w.count;
                    touched += 1;
                    kept += w.before.as_ref().map_or(0, Vec::len);
                    match (w.before, w.found.stamp) {
                        (Some(b), Some(stamp)) if kept <= MAX_KEPT => undo.files.push((path, b, stamp)),
                        _ => lost = true,
                    }
                    if same {
                        self.folder.update(&key, None, w.found, &w.places);
                    }
                }
                Err(e) => {
                    match e {
                        Refused::Changed => changed += 1,
                        Refused::Lossy => lossy += 1,
                        Refused::File(e) => {
                            let e = e.message(self.lang.is_turkish());
                            problem = Some(fill(self.t(T::SaveFailed), &[&path.to_string_lossy(), &e]));
                        }
                    }
                    if same {
                        self.rescan(key, None, vec![]);
                    }
                }
            }
        }
        for e in docs {
            match self.replace_in_doc(e, same, frame) {
                Some((n, u)) => {
                    count += n;
                    touched += 1;
                    undo.docs.push(u);
                }
                None => changed += 1,
            }
        }
        // Eksik geri alma dosyaları tutarsız bırakırdı; ya hepsi ya hiçbiri.
        if touched > 0 {
            self.folder.undo = (!lost).then_some(undo);
        }
        let text = fill(self.t(T::FolderReplaced), &[&number(count), &number(touched)]);
        self.toasts.info(text);
        for (n, t) in [(changed, T::FolderChanged), (lossy, T::FolderLossy)] {
            if n > 0 {
                self.toasts.error(fill(self.lang.t(t), &[&number(n)]));
            }
        }
        if let Some(p) = problem {
            self.toasts.error(p);
        }
    }

    fn replace_in_doc(&mut self, e: Edited, same: bool, frame: &Frame) -> Option<(usize, Reverted)> {
        let id = e.doc.id;
        let clean = self
            .ws
            .docs
            .get(&id)
            .is_some_and(|d| !d.is_dirty() && d.alert.is_none() && d.stamp.is_some());
        let known: Vec<_> = e.positions.into_iter().zip(e.done.positions).collect();
        let done = self.with_doc(id, |a| {
            if a.ws.active_doc().map(|d| d.key()) != Some(e.doc) || a.is_read_only() {
                return false;
            }
            let caret = a.ws.active_tab().map_or(0, |t| t.view.primary().head);
            let to = known.iter().find(|k| k.0 == caret).map_or(0, |k| k.1);
            a.apply_mapped(&e.done.edits, vec![Selection::caret(to)], known)
        });
        if done != Some(true) {
            return None;
        }
        let d = self.ws.docs.get(&id)?;
        let shown = (d.key(), d.buffer.snapshot());
        if same {
            self.rescan(e.key, Some(shown), e.places);
        }
        if clean {
            self.save_doc(id, frame);
        }
        let after = self.ws.docs.get(&id)?.key().revision;
        let undo = Reverted {
            id,
            generation: e.doc.generation,
            before: e.doc.revision,
            after,
            saved: clean,
        };
        Some((e.done.count, undo))
    }

    /// Son klasörde değiştirmeyi geri alır. Sonradan değişmiş dosyalar olduğu gibi kalır.
    pub fn undo_folder_replace(&mut self, frame: &Frame) {
        if self.folder.replacing {
            return;
        }
        let Some(undo) = self.folder.undo.take() else {
            return;
        };
        self.folder.replacing = true;
        let ctx = self.jobs.context().clone();
        let mut failed = 0;
        for u in undo.docs {
            let done = self.with_doc(u.id, |a| {
                let now = |a: &Self| a.ws.active_doc().map(|d| (d.generation, d.key().revision));
                if now(a) != Some((u.generation, u.after)) || a.is_read_only() {
                    return false;
                }
                // Kayıtta yapılan düzeltmeler ayrı bir adımdır.
                for _ in 0..3 {
                    a.editor_command(Command::Undo, &ctx);
                    if now(a) == Some((u.generation, u.before)) {
                        return true;
                    }
                }
                false
            });
            if done != Some(true) {
                failed += 1;
            } else if u.saved {
                self.save_doc(u.id, frame);
            }
        }
        let files = undo.files;
        self.jobs.spawn(
            move |_| {
                let done = parallel(&files, |(path, bytes, stamp)| {
                    rp_text::save_bytes(bytes, path, Some(*stamp)).is_ok()
                });
                let bad = done.iter().filter(|ok| !**ok).count();
                Msg::FolderReplace(ReplaceMsg::Undone(failed + bad))
            },
            || Msg::FolderReplace(ReplaceMsg::Failed),
        );
    }
}
