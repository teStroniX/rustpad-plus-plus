//! Pencereli tarama. Her pencerede eşleşmenin *başlangıcı* `decided` sınırından küçükse sonuç
//! kesindir; değilse tarama o noktadan yeni pencereyle sürer. Böylece parça ve pencere
//! sınırına denk gelen eşleşmeler kaçmaz.
use crate::pattern::Compiled;
use crate::{Cancel, MAX_REGEX_SPAN};
use regex_automata::Input;
use rp_text::Snapshot;
use std::borrow::Cow;
use std::ops::Range;

/// Pencere kenarında `^`, `$`, `\b` için gereken en uzun komşu karakter.
pub(crate) const CONTEXT: usize = 4;

/// Parçalı bayt kaynağı; testlerde çok küçük parçalarla taklit edilir.
pub(crate) trait Source {
    fn len(&self) -> usize;
    fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]>;

    /// Aralık tek parçadaysa kopyalamadan verir.
    fn load(&self, range: Range<usize>) -> Cow<'_, [u8]> {
        let mut chunks = self.chunks(range.clone());
        let Some(first) = chunks.next() else {
            return Cow::Borrowed(&[]);
        };
        if first.len() >= range.len() {
            return Cow::Borrowed(first);
        }
        let mut out = Vec::with_capacity(range.len());
        out.extend_from_slice(first);
        for c in chunks {
            out.extend_from_slice(c);
        }
        Cow::Owned(out)
    }
}

impl Source for Snapshot {
    fn len(&self) -> usize {
        self.len()
    }
    fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]> {
        self.chunks(range)
    }
}

impl Source for &[u8] {
    fn len(&self) -> usize {
        (**self).len()
    }
    fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]> {
        std::iter::once(&self[range])
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub initial: usize,
    pub max: usize,
    /// Sınırsız desenlerde garanti edilen eşleşme uzunluğu.
    pub span: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            initial: 64 << 10,
            max: 4 << 20,
            span: MAX_REGEX_SPAN,
        }
    }
}

pub(crate) struct Scan<'a, S> {
    pub src: &'a S,
    pub c: &'a Compiled,
    pub limits: Limits,
    pub cancel: &'a Cancel,
}

impl<S: Source> Scan<'_, S> {
    pub fn first(&self, from: usize) -> Option<Range<usize>> {
        let mut found = None;
        self.run(from, self.src.len(), usize::MAX, false, &mut |m| {
            found = Some(m);
            false
        });
        found
    }

    pub fn each(&self, range: Range<usize>, f: &mut dyn FnMut(Range<usize>) -> bool) {
        self.run(range.start, range.end.min(self.src.len()), usize::MAX, false, f);
    }

    /// Bloklar halinde geriye gider, her blokta ileri tarayıp son eşleşmeyi alır.
    /// Düz metinde üst üste binen eşleşmeler de sayılır. Regex'te sıra `each` ile aynı olsun
    /// diye blok satır başından başlar; bu mümkün değilse eşleşme bloğun ilk eşleşmesi
    /// olmaktan çıkana dek blok geriye genişletilir.
    pub fn last(&self, before: usize) -> Option<Range<usize>> {
        let before = before.min(self.src.len());
        let mut hi = before;
        let mut size = self.limits.initial.max(1);
        loop {
            let mut lo = hi.saturating_sub(size);
            let mut synced = lo == 0 || self.c.literal;
            if !synced
                && !self.c.multi_line
                && let Some(start) = self.line_start_in(lo, hi)
            {
                lo = start;
                synced = true;
            }
            let mut found = None;
            let mut count = 0usize;
            self.run(lo, self.src.len(), hi, self.c.literal, &mut |m| {
                if m.end > before {
                    return self.c.literal;
                }
                found = Some(m);
                count += 1;
                true
            });
            if self.cancel.is_cancelled() {
                return None;
            }
            match found {
                Some(_) if synced || count > 1 || size >= self.limits.span => return found,
                // Tek eşleşme, bloktan önce başlayan bir eşleşmenin kuyruğu olabilir.
                Some(_) => size *= 2,
                None if lo == 0 => return None,
                None => {
                    hi = lo - 1;
                    size = (size * 2).min(self.limits.max);
                }
            }
        }
    }

    /// `lo..=hi` içindeki ilk satır başı; `lo > 0` olmalı.
    fn line_start_in(&self, lo: usize, hi: usize) -> Option<usize> {
        let mut pos = lo - 1;
        for c in self.src.chunks(pos..hi) {
            if let Some(i) = memchr::memchr(b'\n', c) {
                return Some(pos + i + 1);
            }
            pos += c.len();
        }
        None
    }

    /// `pos..=max_start` içinde başlayıp `limit`i aşmayan eşleşmeleri verir.
    /// `overlap` ise arama eşleşmenin sonundan değil, başından bir sonraki bayttan sürer.
    fn run(
        &self,
        mut pos: usize,
        limit: usize,
        max_start: usize,
        overlap: bool,
        f: &mut dyn FnMut(Range<usize>) -> bool,
    ) {
        let max_start = max_start.min(limit);
        let margin = self.c.max_len.unwrap_or(self.limits.span);
        let mut size = self.limits.initial.max(1);
        let mut last_end = None;
        while pos <= max_start && !self.cancel.is_cancelled() {
            let end = limit.min(pos.saturating_add(size));
            let base = pos.saturating_sub(CONTEXT);
            let hay = self.src.load(base..self.src.len().min(end + CONTEXT));
            let decided = if end == limit {
                usize::MAX
            } else {
                let by_len = (end + 1).saturating_sub(margin);
                let by_line = if self.c.multi_line {
                    0
                } else {
                    memchr::memrchr(b'\n', &hay[pos - base..end - base]).map_or(0, |i| pos + i + 1)
                };
                by_len.max(by_line)
            };
            if decided <= pos {
                size = size.saturating_mul(2).min(margin.saturating_mul(2).max(size + 1));
                continue;
            }
            while pos < decided && pos <= end {
                if pos > max_start || self.cancel.is_cancelled() {
                    return;
                }
                let input = Input::new(&*hay).span(pos - base..end - base);
                let m = match self.c.re.search(&input) {
                    Some(m) if m.start() + base < decided => m.start() + base..m.end() + base,
                    _ => {
                        pos = decided;
                        break;
                    }
                };
                if m.start > max_start {
                    return;
                }
                let local = m.start - base..m.end - base;
                let skip = (m.is_empty() && (last_end == Some(m.end) || inside_char(&hay, local.start)))
                    || (self.c.check_word && !is_whole_word(&hay, local));
                if skip {
                    pos = m.start + 1;
                    continue;
                }
                last_end = Some(m.end);
                pos = if overlap || m.is_empty() {
                    m.start + 1
                } else {
                    m.end
                };
                if !f(m) {
                    return;
                }
            }
            size = size.max((size * 2).min(self.limits.max));
        }
    }
}

/// `i`, geçerli bir UTF-8 karakterin ortasında mı?
pub(crate) fn inside_char(hay: &[u8], i: usize) -> bool {
    if !hay.get(i).is_some_and(|b| is_continuation(*b)) {
        return false;
    }
    (i.saturating_sub(3)..i)
        .rev()
        .find(|&start| !is_continuation(hay[start]))
        .is_some_and(|start| decode_first(&hay[start..]).is_some_and(|c| start + c.len_utf8() > i))
}

fn is_continuation(b: u8) -> bool {
    b & 0xC0 == 0x80
}

fn decode_first(b: &[u8]) -> Option<char> {
    let len = match *b.first()? {
        0..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    std::str::from_utf8(b.get(..len)?).ok()?.chars().next()
}

fn decode_last(b: &[u8]) -> Option<char> {
    let start = (b.len().saturating_sub(4)..b.len())
        .rev()
        .find(|&i| !is_continuation(b[i]))?;
    decode_first(&b[start..]).filter(|c| start + c.len_utf8() == b.len())
}

fn is_whole_word(hay: &[u8], m: Range<usize>) -> bool {
    let word = |c: Option<char>| c.is_some_and(regex_syntax::is_word_character);
    let glued = |i: usize| word(decode_last(&hay[..i])) && word(decode_first(&hay[i..]));
    !glued(m.start) && !glued(m.end)
}
