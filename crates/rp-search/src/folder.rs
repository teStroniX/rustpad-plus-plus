//! Klasörde arama.
use crate::scan::{Source, inside_char};
use crate::{Cancel, FileHits, FolderHit, FolderQuery, Matcher, OpenFile, SearchError};
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{WalkBuilder, WalkState};
use rp_text::{FileStamp, Snapshot};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Bundan büyük dosyalar yürüyüşten sonra tek tek işlenir; bellek kullanımı böyle sınırlanır.
const LARGE_FILE: u64 = 16 << 20;
const SNIFF: usize = 8 << 10;
const EXCERPT_BEFORE: usize = 100;
const EXCERPT_AFTER: usize = 300;

type Sink<'a> = &'a (dyn Fn(FileHits) + Sync);
/// Bir seferde bildirilen eşleşme; çok eşleşmeli dosyanın sonuçları da akar.
const BATCH: usize = 1000;

/// Klasörü paralel tarar. İkili dosyaları atlar. `sink` birden çok iş parçacığından çağrılır;
/// bir dosyanın eşleşmeleri sırayla ve gerekirse birden çok parçada gelir.
///
/// `open` içindeki dosyalarda diskteki içerik yerine verilen metin aranır; bunlar eşleşme
/// olmasa da bir kez bildirilir. Nokta ile başlayan dosyalar da aranır; `.git`, `.hg` ve `.svn`
/// klasörleri hiç açılmaz. Okunamayan dosya ve alt klasörler sessizce atlanır; `root`
/// açılamıyorsa `MissingRoot` döner.
pub fn search_folder(
    q: &FolderQuery,
    open: &[OpenFile],
    c: &Cancel,
    sink: &(dyn Fn(FileHits) + Sync),
) -> Result<(), SearchError> {
    search_with(q, open, c, sink, LARGE_FILE)
}

/// Tek dosyada en çok `limit` kadar eşleşme arar; `open` verilirse disk yerine o metinde.
/// Dosya okunamıyorsa sonuç boştur.
pub fn search_file(m: &Matcher, path: &Path, open: Option<&Snapshot>, limit: usize) -> FileHits {
    let c = &Cancel::default();
    let out = Mutex::new(FileHits {
        path: path.into(),
        stamp: None,
        hits: vec![],
    });
    let sink = |mut f: FileHits| {
        let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
        out.stamp = out.stamp.or(f.stamp);
        out.hits.append(&mut f.hits);
        if out.hits.len() >= limit {
            out.hits.truncate(limit);
            c.cancel();
        }
    };
    match open {
        Some(s) => report(m, s, path, None, true, c, &sink),
        None => {
            let large = fs::metadata(path).is_ok_and(|m| m.len() > LARGE_FILE);
            let _ = if large {
                search_large(m, path, c, &sink)
            } else {
                search_small(m, path, &mut vec![], c, &sink)
            };
        }
    }
    out.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Klasördeki dosyaları aramayla aynı kurallarla, öbek öbek listeler.
pub fn list_files(
    root: &Path,
    respect_gitignore: bool,
    c: &Cancel,
    sink: &(dyn Fn(Vec<PathBuf>) + Sync),
) -> Result<(), SearchError> {
    struct Batch<'a>(Vec<PathBuf>, &'a (dyn Fn(Vec<PathBuf>) + Sync));
    impl Drop for Batch<'_> {
        fn drop(&mut self) {
            if !self.0.is_empty() {
                (self.1)(std::mem::take(&mut self.0));
            }
        }
    }
    check_root(root)?;
    walker(root, respect_gitignore, None).build_parallel().run(|| {
        let mut batch = Batch(vec![], sink);
        Box::new(move |entry| {
            if c.is_cancelled() {
                return WalkState::Quit;
            }
            if let Ok(e) = entry
                && e.file_type().is_some_and(|t| t.is_file())
            {
                batch.0.push(e.into_path());
                if batch.0.len() >= BATCH {
                    sink(std::mem::take(&mut batch.0));
                }
            }
            WalkState::Continue
        })
    });
    Ok(())
}

fn check_root(root: &Path) -> Result<(), SearchError> {
    let missing = |_| SearchError::MissingRoot(root.to_path_buf());
    if fs::metadata(root).map_err(missing)?.is_dir() {
        fs::read_dir(root).map_err(missing)?;
    }
    Ok(())
}

fn walker(root: &Path, gitignore: bool, globs: Option<Override>) -> WalkBuilder {
    let mut walk = WalkBuilder::new(root);
    walk.hidden(false)
        .threads(std::thread::available_parallelism().map_or(4, usize::from))
        .parents(gitignore)
        .ignore(gitignore)
        .git_ignore(gitignore)
        .git_global(gitignore)
        .git_exclude(gitignore)
        .require_git(false)
        // Süzgeç `overrides` ile verilmez: orada `*.rs`, .gitignore kurallarını ezerdi.
        .filter_entry(move |e| {
            let dir = e.file_type().is_some_and(|t| t.is_dir());
            let vcs = dir && matches!(e.file_name().to_str(), Some(".git" | ".hg" | ".svn"));
            let out = |g: &Override| g.matched(e.path(), dir).is_ignore();
            e.depth() == 0 || (!vcs && !globs.as_ref().is_some_and(out))
        });
    walk
}

/// Açık dosyaları yürüyüşteki yollarla eşler; Windows'ta harf büyüklüğü ayırt edilmez.
fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) {
        s.replace('/', "\\").to_lowercase()
    } else {
        s.into_owned()
    }
}

pub(crate) fn search_with(
    q: &FolderQuery,
    open: &[OpenFile],
    c: &Cancel,
    sink: Sink,
    large: u64,
) -> Result<(), SearchError> {
    let matcher = Matcher::new(&q.query)?;
    let globs = parse_globs(q)?;
    if q.open_only {
        for f in open.iter().filter(|f| !globs.matched(&f.path, false).is_ignore()) {
            report(&matcher, &f.text, &f.path, None, true, c, sink);
        }
        return Ok(());
    }
    check_root(&q.root)?;
    let open: HashMap<String, &OpenFile> = open.iter().map(|f| (path_key(&f.path), f)).collect();
    let big = Mutex::new(Vec::<PathBuf>::new());
    walker(&q.root, q.respect_gitignore, Some(globs))
        .build_parallel()
        .run(|| {
            // Her iş parçacığı kendi regex önbelleğini kullanır.
            let matcher = matcher.clone();
            let (big, open) = (&big, &open);
            let mut data = vec![];
            Box::new(move |entry| {
                if c.is_cancelled() {
                    return WalkState::Quit;
                }
                if let Ok(e) = entry
                    && e.file_type().is_some_and(|t| t.is_file())
                {
                    let shown = (!open.is_empty())
                        .then(|| open.get(&path_key(e.path())))
                        .flatten();
                    if let Some(f) = shown {
                        report(&matcher, &f.text, e.path(), None, true, c, sink);
                    } else if e.metadata().is_ok_and(|m| m.len() > large) {
                        big.lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(e.into_path());
                    } else {
                        let _ = search_small(&matcher, e.path(), &mut data, c, sink);
                    }
                }
                WalkState::Continue
            })
        });

    for path in big.into_inner().unwrap_or_else(PoisonError::into_inner) {
        if c.is_cancelled() {
            break;
        }
        let _ = search_large(&matcher, &path, c, sink);
    }
    Ok(())
}

/// Virgül ya da noktalı virgülle ayrılmış kalıplar; `{a,b}` içindeki virgül ayırmaz.
fn split_globs(text: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    text.split(move |c| {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        c == ';' || (c == ',' && depth == 0)
    })
    .map(str::trim)
    .filter(|g| !g.is_empty())
}

/// `src` ve `*.rs` her derinlikte, `./src` yalnızca kökte eşleşir; klasör adı içindekileri de kapsar.
fn parse_globs(q: &FolderQuery) -> Result<Override, SearchError> {
    let bad = |g: &str| SearchError::BadGlob(g.to_string());
    let mut b = OverrideBuilder::new(&q.root);
    b.case_insensitive(true).map_err(|_| bad(&q.include))?;
    let lists = [(&q.include, false), (&q.exclude, true)];
    for (g, exclude) in lists
        .iter()
        .flat_map(|(l, x)| split_globs(l).map(move |g| (g, *x)))
    {
        let (body, not) = g.strip_prefix('!').map_or((g, false), |g| (g, true));
        let body = if cfg!(windows) {
            body.replace('\\', "/")
        } else {
            body.to_owned()
        };
        let body = body.trim_end_matches('/');
        let body = match body.strip_prefix("./").or_else(|| body.strip_prefix('/')) {
            Some(b) => format!("/{b}"),
            None if body == "." => "/**".to_owned(),
            None => format!("**/{body}"),
        };
        let sign = if exclude != not { "!" } else { "" };
        b.add(&format!("{sign}{body}")).map_err(|_| bad(g))?;
        if !body.ends_with("/**") {
            b.add(&format!("{sign}{body}/**")).map_err(|_| bad(g))?;
        }
    }
    b.build().map_err(|_| bad(&q.include))
}

fn is_utf16(head: &[u8]) -> bool {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    // BOM'suz UTF-16: ASCII ağırlıklı metinde NUL'lar hep aynı yarıdadır.
    let nul = |odd: usize| head.iter().skip(odd).step_by(2).filter(|&&b| b == 0).count();
    let (even, odd, pairs) = (nul(0), nul(1), head.len() / 2);
    pairs > 1 && even.max(odd) > pairs * 2 / 5 && even.min(odd) <= pairs / 20
}

fn is_binary(head: &[u8]) -> bool {
    !is_utf16(head) && memchr::memchr(0, head).is_some()
}

fn read_head(file: &mut File, data: &mut Vec<u8>) -> io::Result<()> {
    data.clear();
    file.take(SNIFF as u64).read_to_end(data)?;
    Ok(())
}

fn search_small(m: &Matcher, path: &Path, data: &mut Vec<u8>, c: &Cancel, sink: Sink) -> io::Result<()> {
    let mut file = File::open(path)?;
    // Okumadan önce alınır: arada değişen dosya, değiştirme sırasında farklı görünür.
    let stamp = stamp_of(&file)?;
    read_head(&mut file, data)?;
    if is_binary(data) {
        return Ok(());
    }
    if is_utf16(data) {
        return search_decoded(m, path, c, sink);
    }
    if data.len() == SNIFF {
        file.read_to_end(data)?;
    }
    drop(file);
    if std::str::from_utf8(data).is_err() {
        return search_decoded(m, path, c, sink);
    }
    // Editörün bellek görüntüsüyle aynı ofsetler: BOM yok, yalnız CR'li dosya LF'e çevrilir.
    let bom = if data.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let text = &mut data[bom..];
    if memchr::memchr(b'\n', text).is_none() {
        for b in text.iter_mut().filter(|b| **b == b'\r') {
            *b = b'\n';
        }
    }
    let text: &[u8] = text;
    report(m, &text, path, Some(stamp), false, c, sink);
    Ok(())
}

fn stamp_of(file: &File) -> io::Result<FileStamp> {
    let m = file.metadata()?;
    Ok(FileStamp {
        len: m.len(),
        modified: m.modified().ok(),
    })
}

fn search_large(m: &Matcher, path: &Path, c: &Cancel, sink: Sink) -> io::Result<()> {
    let mut head = vec![];
    read_head(&mut File::open(path)?, &mut head)?;
    if is_binary(&head) {
        return Ok(());
    }
    search_decoded(m, path, c, sink)
}

fn search_decoded(m: &Matcher, path: &Path, c: &Cancel, sink: Sink) -> io::Result<()> {
    let loaded = rp_text::open(path, None).map_err(io::Error::other)?;
    let text = loaded.buffer.snapshot();
    report(m, &text, path, Some(loaded.stamp), false, c, sink);
    Ok(())
}

/// `always`: eşleşme yoksa da boş liste bildirilir.
fn report<S: Source>(
    m: &Matcher,
    src: &S,
    path: &Path,
    stamp: Option<FileStamp>,
    always: bool,
    c: &Cancel,
    sink: Sink,
) {
    let mut shared: Option<Arc<Path>> = None;
    let mut send = |hits: Vec<FolderHit>| {
        let path = shared.get_or_insert_with(|| path.into()).clone();
        sink(FileHits { path, stamp, hits });
    };
    let mut line = 0;
    let mut counted = 0;
    let mut hits = vec![];
    let mut sent = false;
    m.scan(src, c).each(0..src.len(), &mut |range| {
        // Satır indeksi arka planda hazırlanıyor olabilir; satırlar burada sayılır.
        line += src
            .chunks(counted..range.start)
            .map(|b| memchr::memchr_iter(b'\n', b).count())
            .sum::<usize>();
        counted = range.start;
        let (text, highlight) = excerpt(src, &range);
        hits.push(FolderHit {
            line,
            text,
            highlight,
            range,
        });
        if hits.len() >= BATCH {
            send(std::mem::take(&mut hits));
            sent = true;
        }
        true
    });
    if !hits.is_empty() || (always && !sent) {
        send(hits);
    }
}

/// Eşleşmenin satırı; uzunsa eşleşme çevresi. Çok satırlı eşleşmenin yalnız ilk satırı gösterilir.
fn excerpt<S: Source>(src: &S, m: &Range<usize>) -> (String, Range<usize>) {
    let base = m.start.saturating_sub(EXCERPT_BEFORE + 4);
    let hay = src.load(base..src.len().min(m.start + EXCERPT_AFTER + 4));
    let at = m.start - base;
    let (mut start, mut cut_start) = match memchr::memrchr(b'\n', &hay[..at]) {
        Some(i) => (i + 1, false),
        None => (0, base > 0),
    };
    if at - start > EXCERPT_BEFORE {
        start = at - EXCERPT_BEFORE;
        cut_start = true;
    }
    let (mut end, mut cut_end) = match memchr::memchr(b'\n', &hay[at..]) {
        Some(i) => (at + i, false),
        None => (hay.len(), base + hay.len() < src.len()),
    };
    if !cut_end && end > at && hay[end - 1] == b'\r' {
        end -= 1;
    }
    if end - at > EXCERPT_AFTER {
        end = at + EXCERPT_AFTER;
        cut_end = true;
    }
    while start < at && inside_char(&hay, start) {
        start += 1;
    }
    while end > at && inside_char(&hay, end) {
        end -= 1;
    }
    let stop = (m.end - base).clamp(at, end);
    let mut text = String::new();
    if cut_start {
        text.push('…');
    }
    text.push_str(&String::from_utf8_lossy(&hay[start..at]));
    let from = text.len();
    text.push_str(&String::from_utf8_lossy(&hay[at..stop]));
    let to = text.len();
    text.push_str(&String::from_utf8_lossy(&hay[stop..end]));
    if cut_end {
        text.push('…');
    }
    (text, from..to)
}
