//! Tek satır ayrıştırma: durum, bozuk UTF-8 ve hata güvenliği.
use crate::kind::{KindCache, Raw, effective};
use crate::lang::{self, Grammar};
use crate::{Language, Span};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};
use syntect::parsing::{ClearAmount, ParseState, ScopeStackOp, SyntaxSet};

/// Bundan uzun satırlar renklendirilmez; durum değişmeden sonraki satıra geçer.
pub const MAX_LINE: usize = 16 * 1024;
/// Hatalı dil tanımlarında kapsam yığınının sınırsız büyümesini önler.
const MAX_DEPTH: usize = 1024;
/// Bundan uzun satırlar yardımcı iş parçacığında ayrıştırılır; syntect yarıda kesilemez ve
/// geri izlemeli desenler uzun satırda saniyeler sürebilir.
const INLINE_LINE: usize = 256;
/// Bu sürede bitmeyen satır renksiz sayılır.
const GIVE_UP: Duration = Duration::from_secs(1);
const MAX_JOBS: usize = 4;
const MAX_SLOW: usize = 4096;

/// Satır başındaki ayrıştırıcı durumu. Eşit durum + aynı metin = aynı sonuç.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    parse: ParseState,
    stack: Vec<Raw>,
    cleared: Vec<Vec<Raw>>,
}

pub fn same(a: &Arc<State>, b: &Arc<State>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

/// syntect çıktısı; ayrıştırma hata verdiyse `None`.
pub type Parsed = Option<(ParseState, Vec<(usize, ScopeStackOp)>)>;

fn run(mut state: ParseState, text: &str, set: &SyntaxSet) -> Parsed {
    let ops = catch_unwind(AssertUnwindSafe(|| state.parse_line(text, set)));
    Some((state, ops.ok()?.ok()?))
}

/// Yardımcı iş parçacığındaki uzun satır.
struct Job {
    start: Arc<State>,
    text: Arc<str>,
    since: Instant,
    result: Receiver<Parsed>,
}

/// Süren iş sayısını, iş bırakılmış olsa bile doğru tutar.
struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub struct Parser {
    grammar: Grammar,
    kinds: KindCache,
    pub initial: Arc<State>,
    text: String,
    jobs: Vec<Job>,
    running: Arc<AtomicUsize>,
    /// Süresi dolan satırlar; aynı metin bir daha denenmez, sonuç kararlı kalır.
    slow: HashSet<u64>,
}

impl State {
    /// Yalnızca ayrıştırma durumu; renk yığını boştur.
    pub fn bare(parse: ParseState) -> Self {
        Self {
            parse,
            stack: vec![],
            cleared: vec![],
        }
    }
}

impl Parser {
    pub fn new(language: Language) -> Option<Self> {
        let grammar = lang::grammar(language)?;
        let initial = Arc::new(State::bare(ParseState::new(grammar.syntax)));
        Some(Self {
            grammar,
            kinds: KindCache::default(),
            initial,
            text: String::new(),
            jobs: vec![],
            running: Arc::default(),
            slow: HashSet::new(),
        })
    }

    /// `line` satır sonu içermez. Dönen aralıklar satırı baştan sona kaplar. Uzun satır `deadline`
    /// anına kadar bitmezse `None`; ayrıştırma arkada sürer, aynı çağrı yinelenince sonucu alır.
    pub fn line(
        &mut self,
        start: &Arc<State>,
        line: &[u8],
        deadline: Option<Instant>,
    ) -> Option<(Arc<State>, Vec<Span>)> {
        let Some((parse, ops)) = self.ops(start, line, deadline)? else {
            return Some((start.clone(), vec![]));
        };
        let mut state = State {
            parse,
            stack: start.stack.clone(),
            cleared: start.cleared.clone(),
        };

        let mut spans: Vec<Span> = Vec::new();
        let mut pos = 0;
        for (at, op) in &ops {
            let at = (*at).min(line.len());
            if at > pos {
                push_span(&mut spans, pos, at, &state.stack);
                pos = at;
            }
            self.apply(&mut state, op);
        }
        if line.len() > pos {
            push_span(&mut spans, pos, line.len(), &state.stack);
        }
        spans.shrink_to_fit();
        let end = if state == **start {
            start.clone()
        } else {
            Arc::new(state)
        };
        Some((end, spans))
    }

    /// Satırın kapsam işlemleri ve sonraki satırın ayrıştırma durumu. Dış `None`: henüz bitmedi;
    /// iç `None`: satır ayrıştırılamadı, durum değişmez.
    pub fn ops(&mut self, start: &Arc<State>, line: &[u8], deadline: Option<Instant>) -> Option<Parsed> {
        if line.len() > MAX_LINE {
            return Some(None);
        }
        self.text.clear();
        for chunk in line.utf8_chunks() {
            self.text.push_str(chunk.valid());
            // Bozuk her bayt tek baytlık bir yer tutucu olur; ofsetler değişmez.
            self.text.extend(chunk.invalid().iter().map(|_| '\u{1A}'));
        }
        self.text.push('\n');

        if line.len() <= INLINE_LINE {
            Some(run(start.parse.clone(), &self.text, self.grammar.set))
        } else {
            self.run_aside(start, deadline)
        }
    }

    /// `self.text` satırını ayrı iş parçacığında ayrıştırır. Dış `None`: henüz bitmedi.
    fn run_aside(&mut self, start: &Arc<State>, deadline: Option<Instant>) -> Option<Parsed> {
        let mut hasher = DefaultHasher::new();
        self.text.hash(&mut hasher);
        let hash = hasher.finish();
        if self.slow.contains(&hash) {
            return Some(None);
        }
        let found = self
            .jobs
            .iter()
            .position(|j| *j.text == *self.text && same(&j.start, start));
        let index = match found {
            Some(i) => i,
            None => self.spawn(start, deadline)?,
        };
        let job = &self.jobs[index];
        let give_up = job.since + GIVE_UP;
        let until = deadline.map_or(give_up, |d| d.min(give_up));
        let result = job
            .result
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        let parsed = match result {
            Ok(parsed) => parsed,
            Err(RecvTimeoutError::Timeout) if Instant::now() < give_up => return None,
            Err(_) => {
                if self.slow.len() >= MAX_SLOW {
                    self.slow.clear();
                }
                self.slow.insert(hash);
                None
            }
        };
        self.jobs.remove(index);
        Some(parsed)
    }

    fn spawn(&mut self, start: &Arc<State>, deadline: Option<Instant>) -> Option<usize> {
        // Bırakılmış işler geri izleme sınırıyla kendiliğinden biter; o zamana dek yenisi açılmaz.
        while self.running.load(Ordering::Acquire) >= MAX_JOBS {
            if deadline.is_some_and(|d| Instant::now() >= d) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if self.jobs.len() >= MAX_JOBS {
            self.jobs.remove(0);
        }
        let text: Arc<str> = self.text.as_str().into();
        let (sender, result) = sync_channel(1);
        self.running.fetch_add(1, Ordering::AcqRel);
        let running = Running(self.running.clone());
        let (state, line, set) = (start.parse.clone(), text.clone(), self.grammar.set);
        let work = move || {
            let _running = running;
            let _ = sender.send(run(state, &line, set));
        };
        // İş parçacığı açılamazsa kanal kapanır ve satır renksiz kalır.
        let _ = std::thread::Builder::new().name("rp-syntax".into()).spawn(work);
        self.jobs.push(Job {
            start: start.clone(),
            text,
            since: Instant::now(),
            result,
        });
        Some(self.jobs.len() - 1)
    }

    fn apply(&mut self, state: &mut State, op: &ScopeStackOp) {
        let stack = &mut state.stack;
        match *op {
            ScopeStackOp::Push(scope) if stack.len() < MAX_DEPTH => stack.push(self.kinds.get(scope)),
            ScopeStackOp::Pop(n) => stack.truncate(stack.len().saturating_sub(n)),
            ScopeStackOp::Clear(amount) => {
                let keep = match amount {
                    ClearAmount::TopN(n) => stack.len().saturating_sub(n),
                    ClearAmount::All => 0,
                };
                let cleared = stack.split_off(keep);
                if state.cleared.len() < MAX_DEPTH {
                    state.cleared.push(cleared);
                }
            }
            ScopeStackOp::Restore => stack.extend(state.cleared.pop().unwrap_or_default()),
            ScopeStackOp::Push(_) | ScopeStackOp::Noop => {}
        }
    }
}

fn push_span(spans: &mut Vec<Span>, start: usize, end: usize, stack: &[Raw]) {
    let kind = effective(stack);
    match spans.last_mut() {
        Some(last) if last.kind == kind => last.range.end = end,
        _ => spans.push(Span {
            range: start..end,
            kind,
        }),
    }
}
