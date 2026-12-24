//! Satırı en son değiştiren commit. Son commit'teki hal sorulur; belgedeki satır oraya
//! farklardan taşınır, bu yüzden yazarken Git yeniden çalıştırılmaz.
use super::{App, GitMsg, find_repo};
use crate::documents::DocId;
use crate::history::Side;
use crate::i18n::T;
use crate::jobs::Msg;
use crate::scm::{Cancel, Runner};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Daha büyük dosyada sorulmaz; Git'in bütün geçmişi taraması gerekir.
const MAX_BYTES: usize = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub hash: String,
    pub author: String,
    pub time: i64,
    pub title: String,
    /// Dosyanın o commit'teki yolu.
    path: String,
    /// Önceki halin commit'i ve yolu; dosyayı ekleyen commit'te yoktur.
    previous: Option<(String, String)>,
}

#[derive(Debug, Default)]
pub struct Blamed {
    commits: Vec<Who>,
    /// Satır başına commit'in sırası ve satırın o commit'teki yeri.
    lines: Vec<(u32, u32)>,
}

/// Süren ya da bitmiş sorgu; bırakılınca Git durdurulur.
pub(super) struct Blame {
    id: u64,
    cancel: Cancel,
    found: Option<Arc<Blamed>>,
}

impl Drop for Blame {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// `git blame --porcelain` çıktısı; commit'in bilgileri yalnızca ilk geçtiği yerde yazar.
fn parse(out: &str) -> Blamed {
    let mut b = Blamed::default();
    let mut known: HashMap<&str, u32> = HashMap::new();
    let mut now = 0;
    // Satırın metni sekme ile başlar; `\r` de içerebilir.
    for line in out.split('\n') {
        if line.starts_with('\t') {
            continue;
        }
        let (key, v) = line.split_once(' ').unwrap_or((line, ""));
        if key.len() >= 40 && key.bytes().all(|c| c.is_ascii_hexdigit()) {
            now = *known.entry(key).or_insert_with(|| {
                b.commits.push(Who {
                    hash: key.to_owned(),
                    ..Default::default()
                });
                b.commits.len() as u32 - 1
            });
            let at = v.split(' ').next().and_then(|n| n.parse::<u32>().ok());
            b.lines.push((now, at.unwrap_or(1).saturating_sub(1)));
            continue;
        }
        let Some(w) = b.commits.get_mut(now as usize) else {
            continue;
        };
        match key {
            "author" => v.clone_into(&mut w.author),
            "author-time" => w.time = v.parse().unwrap_or(0),
            "summary" => v.clone_into(&mut w.title),
            "filename" => v.clone_into(&mut w.path),
            "previous" => w.previous = v.split_once(' ').map(|(c, p)| (c.to_owned(), p.to_owned())),
            _ => {}
        }
    }
    b
}

fn blame(file: &Path, cancel: &Cancel) -> Option<Blamed> {
    let root = find_repo(file)?.root;
    let path = file.strip_prefix(&root).ok()?.to_str()?;
    let g = Runner {
        root: &root,
        cancel: Some(cancel),
    };
    // Commit verildiğinden diskteki dosya okunmaz, deponun süzgeçleri çalışmaz.
    let args = ["blame", "--porcelain", "--no-textconv", "HEAD", "--", path];
    let out = g.exec(&args, None, false).ok()?;
    Some(parse(&String::from_utf8_lossy(&out)))
}

impl App {
    /// Etkin belgenin satırlarının sahibini bir kez sorar.
    pub(super) fn sync_blame(&mut self) {
        if !self.settings.git_blame {
            for t in self.git.docs.values_mut() {
                t.blame = None;
            }
            return;
        }
        let Some(id) = self.ws.active_id().filter(|_| !self.is_comparing()) else {
            return;
        };
        let Some(t) = self.git.docs.get_mut(&id) else {
            return;
        };
        // Karşılaştırma bitmeden satırlar eşlenemez.
        if t.blame.is_some() || t.loading || t.compared.is_none() {
            return;
        }
        let base = t.loaded.as_ref().and_then(|l| l.base.as_ref());
        if base.is_none_or(|b| b.len() > MAX_BYTES) {
            return;
        }
        self.git.next += 1;
        let (job, cancel) = (self.git.next, Cancel::default());
        t.blame = Some(Blame {
            id: job,
            cancel: cancel.clone(),
            found: None,
        });
        let file = t.source.path.clone();
        let done = move |found| {
            Msg::Git(GitMsg::Blamed {
                doc: id,
                id: job,
                found,
            })
        };
        self.jobs
            .spawn(move |_| done(blame(&file, &cancel)), move || done(None));
    }

    pub(super) fn on_blamed(&mut self, doc: DocId, id: u64, found: Option<Blamed>) {
        let t = self.git.docs.get_mut(&doc).and_then(|t| t.blame.as_mut());
        if let Some(b) = t.filter(|b| b.id == id) {
            b.found = found.map(Arc::new);
        }
    }

    /// Satırı son değiştiren commit ve satırın oradaki yeri. Commit'e girmemiş satırda `None`.
    pub fn line_author(&self, doc: DocId, line: usize) -> Option<(&Who, usize)> {
        let t = self.git.docs.get(&doc)?;
        let d = self.ws.docs.get(&doc)?;
        let b = t.blame.as_ref()?.found.as_ref()?;
        if t.compared != Some(d.key()) {
            return None;
        }
        // Satırdan önceki son fark, eski metindeki yerini belirler.
        let n = t.hunks.partition_point(|h| h.right.end <= line);
        if t.hunks.get(n).is_some_and(|h| h.right.contains(&line)) {
            return None;
        }
        let old = match n.checked_sub(1).map(|i| &t.hunks[i]) {
            Some(h) => line - h.right.end + h.left.end,
            None => line,
        };
        let (c, at) = *b.lines.get(old)?;
        Some((b.commits.get(c as usize)?, at as usize))
    }

    /// İmleçteki satırı değiştiren commit'in dosyada yaptığını gösterir.
    pub fn show_line_commit(&mut self) {
        let line = self.caret_line();
        let id = self.ws.active_id().filter(|_| !self.is_comparing());
        let Some((who, at)) = id.and_then(|id| self.line_author(id, line)) else {
            return self.toasts.info(self.t(T::BlameNone));
        };
        let (commit, path) = match &who.previous {
            Some((c, p)) => (Some(c.clone()), p.clone()),
            None => (None, who.path.clone()),
        };
        let after = Side::Old {
            commit: Some(who.hash.clone()),
            path: who.path.clone(),
        };
        self.compare_versions([Side::Old { commit, path }, after], Some(at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_is_parsed() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let out = format!(
            "{a} 1 1 2\nauthor Ada Işık\nauthor-time 1700000000\nsummary ilk iş\nboundary\nfilename eski ad.txt\n\tauthor sahte\n\
             {a} 2 2\n\t\n{b} 7 3 1\nauthor Cem\nauthor-time 1\nsummary ek\nprevious {a} eski ad.txt\nfilename yeni.txt\n\tx\r\n"
        );
        let got = parse(&out);
        assert_eq!(got.lines, [(0, 0), (0, 1), (1, 6)]);
        assert_eq!(got.commits[0].author, "Ada Işık");
        assert_eq!(
            (&*got.commits[0].title, got.commits[0].previous.is_none()),
            ("ilk iş", true)
        );
        assert_eq!(got.commits[1].previous, Some((a, "eski ad.txt".into())));
    }
}
