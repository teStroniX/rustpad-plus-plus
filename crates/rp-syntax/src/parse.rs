//! Tek satır ayrıştırma: durum, bozuk UTF-8 ve hata güvenliği.
use crate::kind::{KindCache, Raw, effective};
use crate::lang::{self, Grammar};
use crate::{Language, Span};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use syntect::parsing::{ClearAmount, ParseState, ScopeStackOp};

/// Bundan uzun satırlar renklendirilmez; durum değişmeden sonraki satıra geçer.
pub const MAX_LINE: usize = 16 * 1024;
/// Hatalı dil tanımlarında kapsam yığınının sınırsız büyümesini önler.
const MAX_DEPTH: usize = 1024;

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

pub struct Parser {
    grammar: Grammar,
    kinds: KindCache,
    pub initial: Arc<State>,
    text: String,
}

impl Parser {
    pub fn new(language: Language) -> Option<Self> {
        let grammar = lang::grammar(language)?;
        let initial = Arc::new(State {
            parse: ParseState::new(grammar.syntax),
            stack: vec![],
            cleared: vec![],
        });
        Some(Self {
            grammar,
            kinds: KindCache::default(),
            initial,
            text: String::new(),
        })
    }

    /// `line` satır sonu içermez. Dönen aralıklar satırı baştan sona kaplar.
    pub fn line(&mut self, start: &Arc<State>, line: &[u8]) -> (Arc<State>, Vec<Span>) {
        if line.len() > MAX_LINE {
            return (start.clone(), vec![]);
        }
        self.text.clear();
        for chunk in line.utf8_chunks() {
            self.text.push_str(chunk.valid());
            // Bozuk her bayt tek baytlık bir yer tutucu olur; ofsetler değişmez.
            self.text.extend(chunk.invalid().iter().map(|_| '\u{1A}'));
        }
        self.text.push('\n');

        let mut state = (**start).clone();
        let (text, set) = (&self.text, self.grammar.set);
        let parsed = catch_unwind(AssertUnwindSafe(|| state.parse.parse_line(text, set)));
        let Ok(Ok(ops)) = parsed else {
            return (start.clone(), vec![]);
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
        (end, spans)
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
