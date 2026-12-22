//! Klasörde arama.
use crate::scan::{Source, inside_char};
use crate::{Cancel, FolderHit, FolderQuery, Matcher, SearchError};
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{WalkBuilder, WalkState};
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Bundan büyük dosyalar yürüyüşten sonra tek tek işlenir; bellek kullanımı böyle sınırlanır.
const LARGE_FILE: u64 = 16 << 20;
const SNIFF: usize = 8 << 10;
const EXCERPT_BEFORE: usize = 100;
const EXCERPT_AFTER: usize = 300;

type Sink<'a> = &'a (dyn Fn(FolderHit) + Sync);

/// Klasörü paralel tarar. İkili dosyaları atlar. `sink` birden çok iş parçacığından çağrılır.
///
/// Nokta ile başlayan dosyalar da aranır; `.git`, `.hg` ve `.svn` klasörleri hiç açılmaz.
/// Süzgeçte `!` ile başlayan kalıp dışlar. Okunamayan dosya ve alt klasörler sessizce atlanır;
/// `root` açılamıyorsa `MissingRoot` döner.
pub fn search_folder(
    q: &FolderQuery,
    c: &Cancel,
    sink: &(dyn Fn(FolderHit) + Sync),
) -> Result<(), SearchError> {
    search_with(q, c, sink, LARGE_FILE)
}

pub(crate) fn search_with(q: &FolderQuery, c: &Cancel, sink: Sink, large: u64) -> Result<(), SearchError> {
    let matcher = Matcher::new(&q.query)?;
    let globs = parse_globs(q)?;
    let missing = |_| SearchError::MissingRoot(q.root.clone());
    if fs::metadata(&q.root).map_err(missing)?.is_dir() {
        fs::read_dir(&q.root).map_err(missing)?;
    }
    let mut walk = WalkBuilder::new(&q.root);
    walk.hidden(false)
        .parents(q.respect_gitignore)
        .ignore(q.respect_gitignore)
        .git_ignore(q.respect_gitignore)
        .git_global(q.respect_gitignore)
        .git_exclude(q.respect_gitignore)
        .require_git(false)
        // Süzgeç `overrides` ile verilmez: orada `*.rs`, .gitignore kurallarını ezerdi.
        .filter_entry(move |e| {
            let dir = e.file_type().is_some_and(|t| t.is_dir());
            let vcs = dir && matches!(e.file_name().to_str(), Some(".git" | ".hg" | ".svn"));
            e.depth() == 0 || (!vcs && !globs.matched(e.path(), dir).is_ignore())
        });

    let big = Mutex::new(Vec::<PathBuf>::new());
    walk.build_parallel().run(|| {
        // Her iş parçacığı kendi regex önbelleğini kullanır.
        let matcher = matcher.clone();
        let big = &big;
        let mut data = vec![];
        Box::new(move |entry| {
            if c.is_cancelled() {
                return WalkState::Quit;
            }
            if let Ok(e) = entry
                && e.file_type().is_some_and(|t| t.is_file())
            {
                if e.metadata().is_ok_and(|m| m.len() > large) {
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

fn parse_globs(q: &FolderQuery) -> Result<Override, SearchError> {
    let bad = |g: &str| SearchError::BadGlob(g.to_string());
    let mut b = OverrideBuilder::new(&q.root);
    b.case_insensitive(true).map_err(|_| bad(&q.globs))?;
    for g in q.globs.split(';').map(str::trim).filter(|g| !g.is_empty()) {
        b.add(g).map_err(|_| bad(g))?;
    }
    b.build().map_err(|_| bad(&q.globs))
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

fn read_head(file: &mut File) -> io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(SNIFF);
    file.take(SNIFF as u64).read_to_end(&mut head)?;
    Ok(head)
}

fn search_small(m: &Matcher, path: &Path, data: &mut Vec<u8>, c: &Cancel, sink: Sink) -> io::Result<()> {
    let mut file = File::open(path)?;
    let head = read_head(&mut file)?;
    if is_binary(&head) {
        return Ok(());
    }
    if is_utf16(&head) {
        return search_decoded(m, path, c, sink);
    }
    data.clear();
    file.rewind()?;
    file.read_to_end(data)?;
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
    report(m, &text, path, c, sink);
    Ok(())
}

fn search_large(m: &Matcher, path: &Path, c: &Cancel, sink: Sink) -> io::Result<()> {
    if is_binary(&read_head(&mut File::open(path)?)?) {
        return Ok(());
    }
    search_decoded(m, path, c, sink)
}

fn search_decoded(m: &Matcher, path: &Path, c: &Cancel, sink: Sink) -> io::Result<()> {
    let loaded = rp_text::open(path, None).map_err(io::Error::other)?;
    report(m, &loaded.buffer.snapshot(), path, c, sink);
    Ok(())
}

fn report<S: Source>(m: &Matcher, src: &S, path: &Path, c: &Cancel, sink: Sink) {
    let mut line = 0;
    let mut counted = 0;
    m.scan(src, c).each(0..src.len(), &mut |range| {
        // Satır indeksi arka planda hazırlanıyor olabilir; satırlar burada sayılır.
        line += src
            .chunks(counted..range.start)
            .map(|b| memchr::memchr_iter(b'\n', b).count())
            .sum::<usize>();
        counted = range.start;
        let (text, highlight) = excerpt(src, &range);
        sink(FolderHit {
            path: path.to_path_buf(),
            line,
            text,
            highlight,
            range,
        });
        true
    });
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
