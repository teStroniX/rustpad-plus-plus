//! Artımlı renklendirme.
//!
//! Küçük belgede baştan itibaren denetim noktaları (satır başı durumu) tutulur. Bir noktanın
//! `broken` işareti, kendisi ile önceki nokta arasındaki metnin durum hesaplandıktan sonra
//! değiştiğini gösterir. İlk kopuk noktaya kadar her durum kesindir. Kopuk bölüm yeniden
//! ayrıştırılınca aynı duruma varılırsa sonraki noktalar olduğu gibi geçerli kalır.
//!
//! Büyük belgede veya uzaktaki görünümde ayrıştırma görünümün biraz üstünden, boş durumla başlar.
use crate::parse::{MAX_LINE, Parser, State, same};
use crate::{Language, PLAIN_TEXT, Span};
use rp_text::{Edit, Snapshot};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Limits {
    /// Bundan büyük belge baştan ayrıştırılmaz (bayt).
    large: usize,
    /// Kesin durum bu kadar geride kalmışsa önce yaklaşık sonuç üretilir (bayt).
    far: usize,
    /// Denetim noktası sıklığı (satır, bayt).
    lines: usize,
    bytes: usize,
    max_checkpoints: usize,
    /// Satır önbelleği sınırı (satır, aralık sayısı).
    max_cached_lines: usize,
    max_cached_spans: usize,
}

const LIMITS: Limits = Limits {
    large: 64 * 1024 * 1024,
    far: 64 * 1024,
    lines: 64,
    bytes: 64 * 1024,
    max_checkpoints: 16 * 1024,
    max_cached_lines: 4096,
    max_cached_spans: 512 * 1024,
};

/// Yaklaşık başlangıçta görünümden önce ayrıştırılan satırlar.
const LEAD_LINES: usize = 100;
const LEAD_ALIGN: usize = 64;
const MAX_LEAD_LINES: usize = 256;
const MAX_LEAD_BYTES: usize = 64 * 1024;

/// `line` satırının başındaki durum.
struct Checkpoint {
    line: usize,
    byte: usize,
    broken: bool,
    state: Arc<State>,
}

/// Renklendirilmiş satır. `start` beklenen durumla aynıysa sonuç geçerlidir.
struct Cached {
    byte: usize,
    /// Satır sonu dahil uzunluk.
    len: usize,
    has_next: bool,
    start: Arc<State>,
    end: Arc<State>,
    spans: Vec<Span>,
}

/// Süre sınırı; her aşama en az bir satır ilerler.
struct Clock {
    deadline: Option<Instant>,
    progressed: bool,
}

impl Clock {
    fn new(start: Instant, budget: Duration) -> Self {
        Self {
            deadline: start.checked_add(budget),
            progressed: false,
        }
    }
    fn expired(&self) -> bool {
        self.progressed && self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}

pub struct Highlighter {
    language: Language,
    limits: Limits,
    /// İlk renklendirmede yüklenir; düz metinde hep `None`.
    parser: Option<Parser>,
    revision: Option<(u64, usize)>,
    /// İlk öğe her zaman belge başıdır.
    checkpoints: Vec<Checkpoint>,
    spacing: usize,
    /// Seyreltme sayacı; sıra numaralarının geçersizleştiğini bildirir.
    thinned: usize,
    cache: BTreeMap<usize, Cached>,
    cache_grew: bool,
    line_buf: Vec<u8>,
}

/// Satırın içeriği `buf`'a okunur (uzun satırda okunmaz).
pub struct LineInfo {
    /// Satır sonu dahil uzunluk.
    pub len: usize,
    pub has_next: bool,
}

/// `pos` konumundaki satırı okur. Sonraki satırın yeri henüz bilinmiyorsa `None`.
pub fn read_line(s: &Snapshot, line: usize, pos: usize, buf: &mut Vec<u8>) -> Option<LineInfo> {
    buf.clear();
    let window = MAX_LINE + 2;
    for chunk in s.chunks(pos..pos.saturating_add(window)) {
        if let Some(i) = chunk.iter().position(|&b| b == b'\n') {
            buf.extend_from_slice(&chunk[..i]);
            let len = buf.len() + 1;
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return Some(LineInfo { len, has_next: true });
        }
        buf.extend_from_slice(chunk);
    }
    if buf.len() < window {
        return Some(LineInfo {
            len: buf.len(),
            has_next: false,
        });
    }
    // Uzun satır: içerik sınırı aştığı için ayrıştırıcı onu düz bırakır.
    match s.line_start(line + 1) {
        Some(next) => Some(LineInfo {
            len: next.saturating_sub(pos),
            has_next: true,
        }),
        None => s.index_ready().then(|| LineInfo {
            len: s.len().saturating_sub(pos),
            has_next: false,
        }),
    }
}

/// Düzenlemelerin satır başlarını nasıl kaydırdığını artan sırada izler.
struct Shift<'a> {
    edits: &'a [Edit],
    next: usize,
    delta: isize,
    line_delta: Option<isize>,
    after: &'a Snapshot,
}

impl<'a> Shift<'a> {
    fn new(edits: &'a [Edit], after: &'a Snapshot) -> Self {
        Self {
            edits,
            next: 0,
            delta: 0,
            line_delta: Some(0),
            after,
        }
    }
    /// `byte` satır başından önceki düzenlemeleri tüketir: (öncesi değişti mi, satır başı duruyor mu).
    fn advance(&mut self, byte: usize) -> (bool, bool) {
        let (mut changed, mut survives) = (false, true);
        while let Some(e) = self.edits.get(self.next) {
            if e.range.start > byte || (e.range.start == byte && !e.range.is_empty()) {
                break;
            }
            // Tam satır başına ekleme: satır sonuyla bitmiyorsa satırın içeriğine aittir.
            let ends_line = e.insert.last() == Some(&b'\n');
            if e.range.start == byte && !ends_line {
                break;
            }
            changed = true;
            if e.range.end > byte {
                survives = false;
                break;
            }
            survives &= e.range.end < byte || ends_line;
            self.delta += e.insert.len() as isize - e.range.len() as isize;
            self.line_delta = None;
            self.next += 1;
        }
        (changed, survives)
    }
    /// Satırın yeni yeri. `advance` sonrası çağrılır.
    fn map(&mut self, line: usize, byte: usize) -> (usize, usize) {
        let byte = byte.saturating_add_signed(self.delta);
        let delta = *self
            .line_delta
            .get_or_insert_with(|| self.after.line_of(byte) as isize - line as isize);
        (line.saturating_add_signed(delta), byte)
    }
    /// Sıradaki düzenleme bu bayttan önce mi başlıyor?
    fn touches(&self, end: usize) -> bool {
        self.edits.get(self.next).is_some_and(|e| e.range.start < end)
    }
}

impl Highlighter {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            limits: LIMITS,
            parser: None,
            revision: None,
            checkpoints: vec![],
            spacing: LIMITS.lines,
            thinned: 0,
            cache: BTreeMap::new(),
            cache_grew: false,
            line_buf: vec![],
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// `edits` uygulandıktan sonra, yeni görüntüyle çağrılır. `edits` önceki koordinatlardadır.
    pub fn edited(&mut self, before: &Snapshot, edits: &[Edit], after: &Snapshot) {
        if self.parser.is_none() || self.revision.is_none() {
            return;
        }
        let delta: isize = edits
            .iter()
            .map(|e| e.insert.len() as isize - e.range.len() as isize)
            .sum();
        let consistent = self.revision == Some((before.revision(), before.len()))
            && before.len().checked_add_signed(delta) == Some(after.len())
            && after.index_ready();
        if !consistent {
            self.reset();
            return;
        }
        self.revision = Some((after.revision(), after.len()));
        let Some(first) = edits.first() else { return };

        if before.len() > self.limits.large || after.len() > self.limits.large {
            self.checkpoints.truncate(1);
        }
        let mut shift = Shift::new(edits, after);
        let mut carry = false;
        let mut kept = 0;
        // Belge başı (0) hiç kaymaz; önündeki satır ekleme sonraki bölümü bozar.
        for i in 1..self.checkpoints.len() {
            let cp = &mut self.checkpoints[i];
            let (changed, survives) = shift.advance(cp.byte);
            carry |= changed | cp.broken;
            if !survives {
                continue;
            }
            (cp.line, cp.byte) = shift.map(cp.line, cp.byte);
            cp.broken = carry;
            carry = false;
            kept += 1;
            self.checkpoints.swap(kept, i);
        }
        self.checkpoints.truncate(kept + 1);

        let mut shift = Shift::new(edits, after);
        for (line, mut c) in self.cache.split_off(&before.line_of(first.range.start)) {
            let (_, survives) = shift.advance(c.byte);
            // Satır sonu olmayan son satırın bitişine ekleme de satırı değiştirir.
            let end = c.byte + c.len + usize::from(!c.has_next);
            if survives && !shift.touches(end) {
                let (line, byte) = shift.map(line, c.byte);
                c.byte = byte;
                self.cache.insert(line, c);
            }
        }
    }

    /// Satırları renklendirir. Çağrı başına yaklaşık `budget` süresini aşmaz; yetişmeyen satırlar
    /// boş döner ve ikinci değer `true` olur (arayüz yeniden çizim ister). `true` iken dönen renkler
    /// geçici olabilir. Dolu dönen satırda aralıklar satırın tamamını kaplar.
    pub fn highlight(
        &mut self,
        s: &Snapshot,
        lines: Range<usize>,
        budget: Duration,
    ) -> (Vec<Vec<Span>>, bool) {
        if self.language.name == PLAIN_TEXT.name || lines.is_empty() {
            return (vec![vec![]; lines.len()], false);
        }
        let started = Instant::now();
        if self.parser.is_none() {
            self.parser = Parser::new(self.language);
        }
        if self.parser.is_none() {
            return (vec![vec![]; lines.len()], false);
        }
        if self.revision != Some((s.revision(), s.len())) {
            self.reset();
            self.revision = Some((s.revision(), s.len()));
        }
        let last = lines.end.min(s.line_count());
        let done = match s.line_start(lines.start) {
            Some(byte) if lines.start < last => self.fill(s, lines.start..last, byte, started, budget),
            _ => s.index_ready(),
        };
        let pending = !done || (last < lines.end && !s.index_ready());
        let spans = lines
            .map(|line| self.cache.get(&line).map_or_else(Vec::new, |c| c.spans.clone()))
            .collect();
        (spans, pending)
    }

    fn reset(&mut self) {
        self.revision = None;
        self.checkpoints.clear();
        self.cache.clear();
        self.spacing = self.limits.lines;
        if let Some(parser) = &self.parser {
            self.checkpoints.push(Checkpoint {
                line: 0,
                byte: 0,
                broken: false,
                state: parser.initial.clone(),
            });
        }
    }

    /// Görünümü önbelleğe doldurur; tümü kesinleştiyse `true`.
    fn fill(
        &mut self,
        s: &Snapshot,
        view: Range<usize>,
        byte: usize,
        started: Instant,
        budget: Duration,
    ) -> bool {
        self.cache_grew = false;
        let mut clock = Clock::new(started, budget);
        let large = s.len() > self.limits.large;
        let approximate = large || !s.index_ready();
        let mut from = view.start;
        let done = if approximate {
            // İndeks bitmemiş küçük belgede kesin sonuç sonraki çağrılarda gelir.
            self.fill_nearby(s, &view, byte, &mut clock, &mut from) && large
        } else {
            let known = self.last_valid(0, view.start);
            // Kesin nokta yakınsa yaklaşık sonuç üretilmez; yoksa ikisi önbellekte birbirini ezer.
            let far = byte.saturating_sub(self.checkpoints[known].byte) > self.limits.far;
            if far && !self.within_reach(known, view.start) {
                let mut first = Clock::new(started, budget / 2);
                self.fill_nearby(s, &view, byte, &mut first, &mut from);
            }
            match self.reach(s, view.start, &mut clock) {
                Some(i) => {
                    from = from.min(self.checkpoints[i].line);
                    self.walk(s, i, view.end, true, &mut clock)
                }
                None => false,
            }
        };
        if self.cache_grew {
            self.evict(from.min(view.start.saturating_sub(MAX_LEAD_LINES))..view.end + MAX_LEAD_LINES);
        }
        done
    }

    /// `line` satırını aşmayan son kesin denetim noktası; `i` kesin olmalıdır.
    fn last_valid(&self, mut i: usize, line: usize) -> usize {
        while let Some(next) = self.checkpoints.get(i + 1) {
            if next.broken || next.line > line {
                break;
            }
            i += 1;
        }
        i
    }

    /// `i` ile `target` arasında onarılacak nokta yok ve uzaklık bir iki aralığı geçmiyor.
    fn within_reach(&self, i: usize, target: usize) -> bool {
        self.checkpoints.get(i + 1).is_none_or(|next| next.line > target)
            && target - self.checkpoints[i].line < 2 * self.spacing
    }

    /// `target` yakınına kadar kesin denetim noktası üretir. Süre yetmezse `None`; ilerleme saklanır.
    fn reach(&mut self, s: &Snapshot, target: usize, clock: &mut Clock) -> Option<usize> {
        let mut i = 0;
        let mut thinned = self.thinned;
        loop {
            i = self.last_valid(i, target);
            if self.within_reach(i, target) {
                return Some(i);
            }
            let end = match self.checkpoints.get(i + 1) {
                Some(next) if next.line <= target => next.line,
                _ => target,
            };
            if clock.expired() || !self.walk(s, i, end, false, clock) {
                return None;
            }
            if self.thinned != thinned {
                thinned = self.thinned;
                i = 0;
            } else if end == target && self.last_valid(i, target) == i {
                return Some(i);
            }
        }
    }

    /// `i` noktasından `end` satırına kadar kesin ayrıştırır ve geçtiği noktaları onarır.
    /// `keep` ise satır sonuçları önbelleğe yazılır.
    fn walk(&mut self, s: &Snapshot, mut i: usize, end: usize, keep: bool, clock: &mut Clock) -> bool {
        let cp = &self.checkpoints[i];
        let (mut line, mut pos, mut state) = (cp.line, cp.byte, cp.state.clone());
        while line < end {
            let Some((len, has_next, next_state)) = self.step(s, line, pos, &state, keep, clock) else {
                // Önbelleğe yazılmayan ilerleme denetim noktası olarak saklanır.
                if !keep && line > self.checkpoints[i].line {
                    self.insert(i, line, pos, state);
                }
                return false;
            };
            if !has_next {
                break;
            }
            line += 1;
            pos += len;
            state = next_state;

            let cp = &self.checkpoints[i];
            let due = line - cp.line >= self.spacing || pos - cp.byte >= self.limits.bytes;
            match self.checkpoints.get_mut(i + 1) {
                Some(next) if next.line == line => {
                    let differs = !same(&next.state, &state);
                    next.broken = false;
                    if differs {
                        next.state = state.clone();
                        if let Some(after) = self.checkpoints.get_mut(i + 2) {
                            after.broken = true;
                        }
                    } else {
                        // Aynı `Arc` paylaşılsın; sonraki karşılaştırmalar ucuzlar.
                        state = next.state.clone();
                    }
                    i += 1;
                }
                Some(next) if !due || next.line - line < self.spacing / 2 => {}
                None if !due => {}
                _ => i = self.insert(i, line, pos, state.clone()),
            }
        }
        true
    }

    /// Tek satır: önbellekten ya da ayrıştırarak. Süre dolduysa veya satır bilinmiyorsa `None`.
    fn step(
        &mut self,
        s: &Snapshot,
        line: usize,
        pos: usize,
        state: &Arc<State>,
        keep: bool,
        clock: &mut Clock,
    ) -> Option<(usize, bool, Arc<State>)> {
        if let Some(c) = self.cache.get(&line)
            && same(&c.start, state)
        {
            return Some((c.len, c.has_next, c.end.clone()));
        }
        if clock.expired() {
            return None;
        }
        let info = read_line(s, line, pos, &mut self.line_buf)?;
        let (end, spans) = self
            .parser
            .as_mut()?
            .line(state, &self.line_buf, clock.deadline)?;
        clock.progressed = true;
        if keep {
            self.cache_grew = true;
            self.cache.insert(
                line,
                Cached {
                    byte: pos,
                    len: info.len,
                    has_next: info.has_next,
                    start: state.clone(),
                    end: end.clone(),
                    spans,
                },
            );
        }
        Some((info.len, info.has_next, end))
    }

    /// `i` noktasından sonra kesin bir nokta ekler, yeni sırasını döndürür.
    fn insert(&mut self, mut i: usize, line: usize, byte: usize, state: Arc<State>) -> usize {
        if self.checkpoints.len() >= self.limits.max_checkpoints {
            i = self.thin(i);
        }
        let previous = &self.checkpoints[i].state;
        let state = if same(previous, &state) {
            previous.clone()
        } else {
            state
        };
        self.checkpoints.insert(
            i + 1,
            Checkpoint {
                line,
                byte,
                broken: false,
                state,
            },
        );
        i + 1
    }

    /// Noktaların yaklaşık yarısını atar; `keep` korunur ve yeni sırası döner.
    fn thin(&mut self, keep: usize) -> usize {
        self.thinned += 1;
        self.spacing = self.spacing.saturating_mul(2);
        let (mut index, mut carry, mut kept, mut new_keep) = (0, false, 0, 0);
        self.checkpoints.retain_mut(|cp| {
            let i = index;
            index += 1;
            carry |= cp.broken;
            if i % 2 == 1 && i != keep {
                return false;
            }
            if i == keep {
                new_keep = kept;
            }
            kept += 1;
            cp.broken = carry;
            carry = false;
            true
        });
        new_keep
    }

    /// Görünümü yakındaki bir durumdan başlayarak yaklaşık renklendirir.
    fn fill_nearby(
        &mut self,
        s: &Snapshot,
        view: &Range<usize>,
        byte: usize,
        clock: &mut Clock,
        from: &mut usize,
    ) -> bool {
        // Hemen üstte önbellek varsa oradan sürer: kaydırırken renkler sabit kalır, aradaki
        // düzenlemenin etkisi aşağı yayılır.
        let lead = view.start.saturating_sub(MAX_LEAD_LINES);
        let known = self
            .cache
            .range(lead..=view.start)
            .find(|(_, c)| c.byte + MAX_LEAD_BYTES >= byte);
        let (mut line, mut pos, mut state);
        if view.start <= MAX_LEAD_LINES && byte <= MAX_LEAD_BYTES {
            // Belge başı yakınsa sonuç her zaman kesindir.
            (line, pos, state) = (0, 0, self.checkpoints[0].state.clone());
        } else if let Some((&first, c)) = known {
            (line, pos, state) = (first, c.byte, c.start.clone());
        } else {
            let i = self.checkpoints.partition_point(|cp| cp.line <= view.start) - 1;
            let cp = &self.checkpoints[i];
            if view.start - cp.line <= MAX_LEAD_LINES && byte - cp.byte <= MAX_LEAD_BYTES {
                (line, pos, state) = (cp.line, cp.byte, cp.state.clone());
            } else {
                line = view.start.saturating_sub(LEAD_LINES);
                line -= line % LEAD_ALIGN;
                pos = s.line_start(line).unwrap_or(byte);
                while byte - pos > MAX_LEAD_BYTES {
                    line += (view.start - line).div_ceil(2);
                    pos = s.line_start(line).unwrap_or(byte);
                }
                let Some(parser) = &self.parser else { return true };
                state = parser.initial.clone();
            }
        }
        *from = line;
        while line < view.end {
            let Some((len, has_next, next)) = self.step(s, line, pos, &state, true, clock) else {
                return false;
            };
            if !has_next {
                break;
            }
            line += 1;
            pos += len;
            state = next;
        }
        true
    }

    fn evict(&mut self, near: Range<usize>) {
        let spans = || self.cache.values().map(|c| c.spans.len()).sum::<usize>();
        if self.cache.len() > self.limits.max_cached_lines || spans() > self.limits.max_cached_spans {
            self.cache.retain(|line, _| near.contains(line));
        }
    }
}

#[cfg(test)]
#[path = "highlighter_tests.rs"]
mod tests;
