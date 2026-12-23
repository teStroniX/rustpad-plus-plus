//! Düzenleme işlemleri ve `Command` gerçeklemeleri. Hepsi `apply` üzerinden geçer.
use crate::mapping::Mapper;
use crate::state::Reveal;
use crate::{Command, EditorOptions, EditorView, brackets, nav};
use rp_syntax::Highlighter;
use rp_text::{Buffer, Edit, EditError, Eol, Selection, Snapshot};
use std::ops::Range;

/// Girinti komutları bundan büyük seçimde (bayt, satır) uygulamaya devredilir.
const INLINE_BYTES: usize = 1 << 20;
const INLINE_LINES: usize = 50_000;
/// "Sonraki eşi seç" en fazla bu kadar bayt tarar.
const FIND_LIMIT: usize = 512 << 20;

fn eol_str(eol: Eol) -> &'static str {
    // Bellekte CR-only dosyalar LF olarak tutulur.
    if eol == Eol::CrLf { "\r\n" } else { "\n" }
}

fn normalize_eol(text: &str, eol: Option<Eol>) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    match eol {
        None => text.to_owned(),
        Some(Eol::CrLf) => t.replace('\n', "\r\n"),
        Some(_) => t,
    }
}

const PAIRS: [(u8, u8); 6] = [
    (b'(', b')'),
    (b'[', b']'),
    (b'{', b'}'),
    (b'"', b'"'),
    (b'\'', b'\''),
    (b'`', b'`'),
];
/// Bundan uzun satırda ayraçlar sayılmaz.
const PAIR_LINE: usize = 1 << 16;

/// Satırdaki açılış ve `close` sayısı eşit mi (tırnakta: çift mi)?
fn balanced(line: &[u8], close: u8) -> bool {
    let count = |c| memchr::memchr_iter(c, line).count();
    match PAIRS.iter().find(|p| p.1 == close) {
        Some((open, _)) if *open != close => count(*open) <= count(close),
        _ => count(close) % 2 == 0,
    }
}

/// İmleç boş bir çiftin ortasında mı?
fn in_pair(s: &Snapshot, p: usize) -> bool {
    let around = p.checked_sub(1).and_then(|i| s.byte_at(i)).zip(s.byte_at(p));
    around.is_some_and(|x| PAIRS.contains(&x))
}

/// Silme yönü ve birimi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Erase {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineLeft,
}

impl EditorView {
    /// Birincili sona alır; `apply` son öğeyi birincil sayar.
    fn primary_to_end(&self, mut sels: Vec<Selection>) -> Vec<Selection> {
        let p = sels.remove(self.primary);
        sels.push(p);
        sels
    }

    /// Seçim başına bir (aralık, metin) uygular. Çakışan silmeler birleşir; değişiklik yoksa `false`.
    fn edit_each(
        &mut self,
        b: &mut Buffer,
        hl: &mut Highlighter,
        items: Vec<(Range<usize>, Vec<u8>)>,
        coalesce: bool,
    ) -> Result<bool, EditError> {
        let ends: Vec<usize> = items.iter().map(|i| i.0.end).collect();
        let mut edits: Vec<Edit> = vec![];
        for (range, insert) in items {
            if range.is_empty() && insert.is_empty() {
                continue;
            }
            match edits.last_mut() {
                Some(l) if range.start < l.range.end => {
                    l.range.end = l.range.end.max(range.end);
                    l.insert.extend(insert);
                }
                _ => edits.push(Edit { range, insert }),
            }
        }
        if edits.is_empty() {
            return Ok(false);
        }
        let m = Mapper::new(&edits);
        let after = ends.iter().map(|e| Selection::caret(m.map(*e, true))).collect();
        let after = self.primary_to_end(after);
        self.apply(b, hl, &edits, after, coalesce)?;
        Ok(true)
    }

    /// Klavyeden metin; ardışık yazma tek geri alma adımıdır (birleştirmeye buffer karar verir).
    pub(crate) fn type_text(
        &mut self,
        b: &mut Buffer,
        hl: &mut Highlighter,
        text: &str,
        o: &EditorOptions,
    ) -> bool {
        let s = b.snapshot();
        let over = self.state.overwrite;
        if o.auto_close
            && !over
            && let &[c] = text.as_bytes()
            && let Some(changed) = self.type_pair(b, hl, &s, c)
        {
            return changed;
        }
        let items = self
            .selections
            .iter()
            .map(|sel| {
                let mut r = sel.range();
                if over && r.is_empty() && r.end < nav::line_at(&s, r.end).1.end {
                    r.end = nav::next(&s, r.end);
                }
                (r, text.as_bytes().to_vec())
            })
            .collect();
        self.edit_each(b, hl, items, true).unwrap_or(false)
    }

    /// Ayraç veya tırnak: seçimi sarar, kapanışını da yazar ya da var olanın üstünden geçer.
    /// `None`: karakter olduğu gibi yazılmalı.
    fn type_pair(&mut self, b: &mut Buffer, hl: &mut Highlighter, s: &Snapshot, c: u8) -> Option<bool> {
        let empty = self.selections.iter().all(Selection::is_empty);
        let close = PAIRS.iter().find(|p| p.0 == c).map(|p| p.1);
        if empty && (close.is_none() || close == Some(c)) && PAIRS.iter().any(|p| p.1 == c) {
            // Satırda kapatılmamış açılış varsa yazılan kapanış ona aittir, atlanmaz.
            let passes = self.selections.iter().all(|sel| {
                let line = nav::line_at(s, sel.head).1;
                s.byte_at(sel.head) == Some(c) && line.len() <= PAIR_LINE && balanced(&s.read(line), c)
            });
            if passes {
                let next = self.selections.iter().map(|x| Selection::caret(x.head + 1));
                self.place(next.collect(), vec![], self.primary);
                self.state.reveal = Some(Reveal::Nearest);
                return Some(false);
            }
        }
        let close = close?;
        // Sözcüğe bitişik tırnak kesme işaretidir; ardından yazı geliyorsa kapanış istenmez.
        let fits = |sel: &Selection| {
            let before = s.read(nav::prev(s, sel.head)..sel.head);
            let word = String::from_utf8_lossy(&before)
                .chars()
                .any(char::is_alphanumeric);
            let next = s.byte_at(sel.head);
            let room = next.is_none_or(|n| n.is_ascii_whitespace() || b")]},;:".contains(&n));
            room && !(c == close && (word || before == [c]))
        };
        if !self.selections.iter().all(|x| !x.is_empty() || empty && fits(x)) {
            return None;
        }
        let mut edits: Vec<Edit> = vec![];
        let mut insert = |at: usize, c: u8| match edits.last_mut() {
            Some(e) if e.range.start == at => e.insert.push(c),
            _ => edits.push(Edit {
                range: at..at,
                insert: vec![c],
            }),
        };
        let mut after = vec![];
        for (i, sel) in self.selections.iter().enumerate() {
            let r = sel.range();
            insert(r.start, c);
            insert(r.end, close);
            let shift = 2 * i + 1;
            after.push(Selection {
                anchor: sel.anchor + shift,
                head: sel.head + shift,
            });
        }
        let after = self.primary_to_end(after);
        Some(self.apply(b, hl, &edits, after, false).is_ok())
    }

    /// `{|}` arasında Enter: imleç bir düzey içeride boş satırda kalır, kapanış altına iner.
    fn open_block(&mut self, b: &mut Buffer, hl: &mut Highlighter, s: &Snapshot, o: &EditorOptions) -> bool {
        let [sel] = self.selections[..] else { return false };
        let p = sel.head;
        if !sel.is_empty() || !in_pair(s, p) || s.byte_at(p).is_none_or(|c| !b"}])".contains(&c)) {
            return false;
        }
        let (_, line) = nav::line_at(s, p);
        let indent = s.read(line.start..nav::first_non_blank(s, &line).min(p));
        let mut insert = eol_str(o.eol).as_bytes().to_vec();
        insert.extend(&indent);
        if o.insert_spaces {
            insert.resize(insert.len() + o.tab_width.max(1), b' ');
        } else {
            insert.push(b'\t');
        }
        let caret = Selection::caret(p + insert.len());
        insert.extend(eol_str(o.eol).as_bytes());
        insert.extend(indent);
        let edit = Edit { range: p..p, insert };
        self.apply(b, hl, &[edit], vec![caret], false).is_ok()
    }

    pub(crate) fn newline(&mut self, b: &mut Buffer, hl: &mut Highlighter, o: &EditorOptions) -> bool {
        let s = b.snapshot();
        if o.auto_close && o.auto_indent && self.open_block(b, hl, &s, o) {
            return true;
        }
        let items = self
            .selections
            .iter()
            .map(|sel| {
                let r = sel.range();
                let (_, lr) = nav::line_at(&s, r.start);
                let indent = lr.start..nav::first_non_blank(&s, &lr).min(r.start);
                let mut t = eol_str(o.eol).as_bytes().to_vec();
                if o.auto_indent {
                    t.extend(s.read(indent));
                }
                (r, t)
            })
            .collect();
        self.edit_each(b, hl, items, false).unwrap_or(false)
    }

    pub(crate) fn erase(
        &mut self,
        b: &mut Buffer,
        hl: &mut Highlighter,
        how: Erase,
        o: &EditorOptions,
    ) -> bool {
        let s = b.snapshot();
        let items = self
            .selections
            .iter()
            .map(|sel| {
                let (r, p) = (sel.range(), sel.head);
                let r = match how {
                    _ if !r.is_empty() => r,
                    // Boş çift birlikte silinir.
                    Erase::Left if o.auto_close && in_pair(&s, p) => p - 1..p + 1,
                    Erase::Left => nav::prev(&s, p)..p,
                    Erase::Right => p..nav::next(&s, p),
                    Erase::WordLeft => nav::word_left(&s, p)..p,
                    Erase::WordRight => p..nav::word_right(&s, p),
                    // Satır başındaysa önceki satırla birleşir.
                    Erase::LineLeft => match nav::line_range(&s, s.line_of(p)).start {
                        start if start < p => start..p,
                        _ => nav::prev(&s, p)..p,
                    },
                };
                (r, vec![])
            })
            .collect();
        let plain = self.selections.iter().all(Selection::is_empty);
        self.edit_each(b, hl, items, plain).unwrap_or(false)
    }

    pub(crate) fn tab(&mut self, b: &mut Buffer, hl: &mut Highlighter, o: &EditorOptions) -> bool {
        let s = b.snapshot();
        let multi = |x: &Selection| !x.is_empty() && s.line_of(x.range().start) != s.line_of(x.range().end);
        if self.selections.iter().any(multi) {
            return self.indent(b, hl, o);
        }
        let tab = o.tab_width.max(1);
        let items = self
            .selections
            .iter()
            .map(|sel| {
                let r = sel.range();
                let t = if o.insert_spaces {
                    let col = self.column(&s, &nav::line_at(&s, r.start).1, r.start, tab) as usize;
                    vec![b' '; tab - col % tab]
                } else {
                    b"\t".to_vec()
                };
                (r, t)
            })
            .collect();
        self.edit_each(b, hl, items, false).unwrap_or(false)
    }

    /// Seçimlerin değdiği satırlar için `f(satır başı, satırın ilk baytları)`; boş olmayan seçimin
    /// sonundaki satır başı sayılmaz. İş satır içi yapılamayacak kadar büyükse `None`.
    fn line_edits(
        &self,
        s: &Snapshot,
        peek: usize,
        mut f: impl FnMut(usize, &[u8]) -> Option<Edit>,
    ) -> Option<Vec<Edit>> {
        if self.selections.iter().map(|x| x.range().len()).sum::<usize>() > INLINE_BYTES {
            return None;
        }
        let mut out = vec![];
        let (mut last, mut lines) = (None, 0);
        for sel in &self.selections {
            let r = sel.range();
            let end = if r.is_empty() { r.end } else { r.end - 1 };
            let first = nav::line_at(s, r.start).1.start;
            // Seçim tek okumayla taranır; satır başına belgeye dönülmez.
            let body = s.read(r.start..end + 1 + peek);
            let head = s.read(first..first + peek);
            let starts = memchr::memchr_iter(b'\n', &body[..(end - r.start).min(body.len())]).map(|i| i + 1);
            for (at, text) in std::iter::once((first, &head[..]))
                .chain(starts.map(|i| (r.start + i, &body[i..(i + peek).min(body.len())])))
            {
                if last.is_none_or(|l| at > l) {
                    last = Some(at);
                    lines += 1;
                    out.extend(f(at, text));
                }
            }
            if lines > INLINE_LINES {
                return None;
            }
        }
        Some(out)
    }

    /// Satır başı düzenlemelerini uygular ya da komutu uygulamaya devreder.
    fn run_line_edits(
        &mut self,
        b: &mut Buffer,
        hl: &mut Highlighter,
        cmd: Command,
        edits: Option<Vec<Edit>>,
    ) -> bool {
        match edits {
            Some(e) => self.edit_lines(b, hl, e),
            None if b.snapshot().index_ready() => {
                self.state.deferred = Some(cmd);
                false
            }
            None => {
                self.state.rejected = true;
                false
            }
        }
    }

    /// Seçimleri koruyarak satır başı düzenlemelerini uygular.
    fn edit_lines(&mut self, b: &mut Buffer, hl: &mut Highlighter, edits: Vec<Edit>) -> bool {
        if edits.is_empty() {
            return false;
        }
        let m = Mapper::new(&edits);
        let after = self
            .selections
            .iter()
            .map(|s| Selection {
                anchor: m.map(s.anchor, s.is_empty()),
                head: m.map(s.head, s.is_empty()),
            })
            .collect();
        let after = self.primary_to_end(after);
        self.apply(b, hl, &edits, after, false).is_ok()
    }

    fn indent(&mut self, b: &mut Buffer, hl: &mut Highlighter, o: &EditorOptions) -> bool {
        let s = b.snapshot();
        let insert = if o.insert_spaces {
            vec![b' '; o.tab_width.max(1)]
        } else {
            b"\t".to_vec()
        };
        // Boş satır girintilenmez; tek satırsa istenerek yapılmıştır.
        let mut blank = vec![];
        let mut edits = self.line_edits(&s, 1, |p, text| {
            let e = Edit {
                range: p..p,
                insert: insert.clone(),
            };
            if matches!(text, [] | [b'\r' | b'\n', ..]) {
                blank.push(e);
                return None;
            }
            Some(e)
        });
        if let Some(list) = edits.as_mut().filter(|l| l.is_empty() && blank.len() == 1) {
            list.append(&mut blank);
        }
        self.run_line_edits(b, hl, Command::Indent, edits)
    }

    pub(crate) fn outdent(&mut self, b: &mut Buffer, hl: &mut Highlighter, o: &EditorOptions) -> bool {
        let s = b.snapshot();
        let edits = self.line_edits(&s, o.tab_width.max(1), |p, head| {
            let spaces = head.iter().take_while(|c| **c == b' ').count();
            let n = spaces + (head.get(spaces) == Some(&b'\t')) as usize;
            (n > 0).then(|| Edit {
                range: p..p + n,
                insert: vec![],
            })
        });
        self.run_line_edits(b, hl, Command::Outdent, edits)
    }

    pub(crate) fn paste_impl(
        &mut self,
        b: &mut Buffer,
        hl: &mut Highlighter,
        text: &str,
    ) -> Result<(), EditError> {
        if text.is_empty() {
            return Ok(());
        }
        let n = self.selections.len();
        let body = text.strip_suffix('\n').unwrap_or(text);
        let spread = n > 1 && memchr::memchr_iter(b'\n', body.as_bytes()).count() + 1 == n;
        let items = if spread {
            let parts = body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
            self.selections
                .iter()
                .zip(parts)
                .map(|(s, l)| (s.range(), l.as_bytes().to_vec()))
                .collect()
        } else {
            let t = normalize_eol(text, self.state.eol).into_bytes();
            self.selections.iter().map(|s| (s.range(), t.clone())).collect()
        };
        self.edit_each(b, hl, items, false).map(|_| ())
    }

    /// Kopyalanacak aralıklar; boş seçim satırın tamamını alır.
    fn copy_ranges(&self, s: &Snapshot) -> Vec<Range<usize>> {
        if self.selections.iter().any(|x| !x.is_empty()) {
            return self
                .selections
                .iter()
                .filter(|x| !x.is_empty())
                .map(Selection::range)
                .collect();
        }
        let mut out: Vec<Range<usize>> = vec![];
        for x in &self.selections {
            let (_, lr) = nav::line_at(s, x.head);
            let r = lr.start..nav::next(s, lr.end);
            if out.last() != Some(&r) {
                out.push(r);
            }
        }
        out
    }

    /// Süzülmüş görünümde yalnızca görünen satırlar kopyalanır.
    fn shown_parts(&self, s: &Snapshot, ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
        let Some(h) = &self.filter else { return ranges };
        let mut out = vec![];
        for r in ranges {
            let last = s.line_of(r.end);
            let mut line = s.line_of(r.start);
            while line <= last {
                if let Some(gone) = h.around(line) {
                    line = gone.end;
                    continue;
                }
                let lr = nav::line_range(s, line);
                let part = r.start.max(lr.start)..r.end.min(nav::next(s, lr.end));
                out.extend((!part.is_empty()).then_some(part));
                line += 1;
            }
        }
        out
    }

    pub(crate) fn copy(&mut self, ctx: &egui::Context, b: &Buffer, o: &EditorOptions) {
        let s = b.snapshot();
        let ranges = self.shown_parts(&s, self.copy_ranges(&s));
        let mut text = Vec::with_capacity(ranges.iter().map(|r| r.len() + 2).sum());
        for (i, r) in ranges.into_iter().enumerate() {
            if i > 0 && text.last() != Some(&b'\n') {
                text.extend_from_slice(eol_str(o.eol).as_bytes());
            }
            s.chunks(r).for_each(|c| text.extend_from_slice(c));
        }
        if !text.is_empty() {
            let text = match String::from_utf8(text) {
                Ok(t) => t,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            };
            if self.state.keep_copies {
                self.state.copied = Some(text.clone());
            }
            ctx.copy_text(text);
        }
    }

    pub(crate) fn cut(
        &mut self,
        ctx: &egui::Context,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> bool {
        self.copy(ctx, b, o);
        if o.read_only {
            return false;
        }
        let edits: Vec<_> = self
            .copy_ranges(&b.snapshot())
            .into_iter()
            .filter(|r| !r.is_empty())
            .map(|range| Edit {
                range,
                insert: vec![],
            })
            .collect();
        if edits.is_empty() {
            return false;
        }
        let m = Mapper::new(&edits);
        let after = self
            .selections
            .iter()
            .map(|x| Selection::caret(m.map(x.head, false)))
            .collect();
        let after = self.primary_to_end(after);
        self.apply(b, hl, &edits, after, false).is_ok()
    }

    fn add_caret(&mut self, ctx: &egui::Context, s: &Snapshot, o: &EditorOptions, dir: i64) {
        let m = self.caches.metrics(ctx, o);
        let mut sels = self.selections.clone();
        let mut goals = std::mem::take(&mut self.state.goals);
        let mut g = self.caches.geo(s, &m, self.state.wrap);
        if goals.len() != sels.len() {
            goals = sels
                .iter()
                .map(|s| {
                    let r = g.row_at(s.head);
                    g.x_of(&r, s.head)
                })
                .collect();
        }
        let i = if dir < 0 { 0 } else { sels.len() - 1 };
        let row = g.row_at(sels[i].head);
        let (to, n) = g.step(row, dir);
        if n == 0 {
            return;
        }
        sels.push(Selection::caret(g.pos_at(&to, goals[i])));
        goals.push(goals[i]);
        let last = sels.len() - 1;
        self.place(sels, goals, last);
        self.state.reveal = Some(Reveal::Nearest);
    }

    fn select_next(&mut self, s: &Snapshot) {
        let cur = self.primary();
        let mut sels = self.selections.clone();
        if cur.is_empty() {
            let w = nav::word_touching(s, cur.head);
            if !w.is_empty() {
                sels[self.primary] = Selection {
                    anchor: w.start,
                    head: w.end,
                };
                self.place(sels, vec![], self.primary);
                self.state.reveal = Some(Reveal::Nearest);
            }
            return;
        }
        let r = cur.range();
        let needle = s.read(r.clone());
        let taken = |c: &Range<usize>| {
            let i = self.selections.partition_point(|x| x.range().end <= c.start);
            self.selections.get(i).is_some_and(|x| x.range().start < c.end)
        };
        let found = find(s, r.end..s.len(), &needle, taken).or_else(|| find(s, 0..r.start, &needle, taken));
        if let Some(a) = found {
            let h = a + needle.len();
            sels.push(if cur.head < cur.anchor {
                Selection { anchor: h, head: a }
            } else {
                Selection { anchor: a, head: h }
            });
            let last = sels.len() - 1;
            self.place(sels, vec![], last);
            self.state.reveal = Some(Reveal::Nearest);
        }
    }

    fn matching_bracket(&mut self, s: &Snapshot) {
        let head = self.primary().head;
        if let Some((p, q)) = brackets::find(s, head, brackets::JUMP_LIMIT) {
            // İmleç parantezin hangi yanındaysa eşinde de aynı yanda kalır.
            let to = if head == p { q } else { q + 1 };
            self.set_selections(vec![Selection::caret(to)]);
        }
    }

    pub(crate) fn has_bookmark(&self, lr: &Range<usize>) -> bool {
        let i = self.bookmarks.partition_point(|p| *p < lr.start);
        self.bookmarks.get(i).is_some_and(|p| *p <= lr.end)
    }

    fn toggle_bookmark(&mut self, s: &Snapshot) {
        let (_, lr) = nav::line_at(s, self.primary().head);
        let i = self.bookmarks.partition_point(|p| *p < lr.start);
        let j = self.bookmarks.partition_point(|p| *p <= lr.end);
        if i < j {
            self.bookmarks.drain(i..j);
        } else {
            self.bookmarks.insert(i, lr.start);
        }
    }

    fn go_bookmark(&mut self, s: &Snapshot, forward: bool) {
        let n = self.bookmarks.len();
        if n == 0 {
            return;
        }
        let (_, lr) = nav::line_at(s, self.primary().head);
        let i = if forward {
            self.bookmarks.partition_point(|p| *p <= lr.end) % n
        } else {
            (self.bookmarks.partition_point(|p| *p < lr.start) + n - 1) % n
        };
        let start = nav::line_at(s, self.bookmarks[i]).1.start;
        self.set_selections(vec![Selection::caret(start)]);
        self.state.reveal = Some(Reveal::Center);
    }

    pub(crate) fn exec_impl(
        &mut self,
        ctx: &egui::Context,
        cmd: Command,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> bool {
        self.state.eol = Some(o.eol);
        self.state.tab = o.tab_width.max(1);
        let s = b.snapshot();
        self.refresh_hidden(&s);
        self.check(&s);
        let edits = matches!(
            cmd,
            Command::Undo | Command::Redo | Command::Indent | Command::Outdent
        );
        if edits && o.read_only {
            return false;
        }
        ctx.request_repaint();
        match cmd {
            Command::Undo => return self.history(b, hl, true),
            Command::Redo => return self.history(b, hl, false),
            Command::Indent => return self.indent(b, hl, o),
            Command::Outdent => return self.outdent(b, hl, o),
            Command::Cut => return self.cut(ctx, b, hl, o),
            Command::Copy => self.copy(ctx, b, o),
            // Görünümü yerinden oynatmaz.
            Command::SelectAll => {
                let all = Selection {
                    anchor: 0,
                    head: s.len(),
                };
                self.place(vec![all], vec![], 0);
            }
            Command::AddCaretAbove => self.add_caret(ctx, &s, o, -1),
            Command::AddCaretBelow => self.add_caret(ctx, &s, o, 1),
            Command::SelectNextOccurrence => self.select_next(&s),
            Command::SingleCaret => {
                let p = self.primary();
                self.place(vec![p], vec![], 0);
            }
            Command::MatchingBracket => self.matching_bracket(&s),
            Command::ToggleBookmark => self.toggle_bookmark(&s),
            Command::NextBookmark => self.go_bookmark(&s, true),
            Command::PrevBookmark => self.go_bookmark(&s, false),
            Command::ClearBookmarks => self.bookmarks.clear(),
            Command::ToggleFold => self.toggle_here(&s),
            Command::FoldAll => self.fold_all(&s),
            Command::UnfoldAll => self.unfold_all(&s),
        }
        false
    }
}

/// `range` içinde, `taken` olmayan ilk eş. Pencere sınırları örtüşmeyle aşılır.
fn find(
    s: &Snapshot,
    range: Range<usize>,
    needle: &[u8],
    taken: impl Fn(&Range<usize>) -> bool,
) -> Option<usize> {
    const WIN: usize = 1 << 20;
    if needle.is_empty() || needle.len() > WIN {
        return None;
    }
    let f = memchr::memmem::Finder::new(needle);
    let mut at = range.start;
    let stop = range.end.min(range.start.saturating_add(FIND_LIMIT));
    while at + needle.len() <= stop {
        let buf = s.read(at..(at + WIN + needle.len() - 1).min(range.end));
        let mut i = 0;
        while let Some(k) = f.find(&buf[i..]) {
            let p = at + i + k;
            let e = p + needle.len();
            // Grafemin ortasından başlayan veya biten eş sayılmaz.
            if !taken(&(p..e)) && nav::snap(s, p) == p && nav::snap(s, e) == e {
                return Some(p);
            }
            i += k + 1;
        }
        at += WIN;
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;
    use rp_syntax::PLAIN_TEXT;

    pub fn options() -> EditorOptions {
        EditorOptions {
            font: egui::FontId::monospace(14.0),
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            line_numbers: true,
            minimap: false,
            read_only: false,
            eol: Eol::Lf,
            font_version: 0,
            line_height: 1.0,
            highlight_line: true,
            caret_blink: true,
            caret_width: 2.0,
            ruler: 0,
            indent_guides: true,
            log_levels: false,
            stick_to_end: false,
            folding: true,
            auto_indent: true,
            auto_close: false,
        }
    }

    pub struct T {
        pub v: EditorView,
        pub b: Buffer,
        pub hl: Highlighter,
        pub o: EditorOptions,
        ctx: egui::Context,
    }

    /// `|` imleç, `[`..`]` seçim (baş sağda).
    pub fn t(text: &str) -> T {
        let (mut raw, mut sels, mut a) = (String::new(), vec![], 0);
        for c in text.chars() {
            match c {
                '|' => sels.push(Selection::caret(raw.len())),
                '[' => a = raw.len(),
                ']' => sels.push(Selection {
                    anchor: a,
                    head: raw.len(),
                }),
                _ => raw.push(c),
            }
        }
        let mut v = EditorView::default();
        v.set_selections(sels);
        T {
            v,
            b: Buffer::from_bytes(raw.into_bytes()),
            hl: Highlighter::new(PLAIN_TEXT),
            o: options(),
            ctx: egui::Context::default(),
        }
    }

    impl T {
        pub fn text(&self) -> String {
            let s = self.b.snapshot();
            String::from_utf8_lossy(&s.read(0..s.len())).into_owned()
        }
        pub fn show(&self) -> String {
            let mut out = self.text().into_bytes();
            for s in self.v.selections().iter().rev() {
                let r = s.range();
                if s.is_empty() {
                    out.insert(r.start, b'|');
                } else {
                    out.insert(r.end, b']');
                    out.insert(r.start, b'[');
                }
            }
            String::from_utf8_lossy(&out).into_owned()
        }
        pub fn exec(&mut self, c: Command) -> bool {
            self.v.exec(&self.ctx, c, &mut self.b, &mut self.hl, &self.o)
        }
        fn typed(&mut self, x: &str) -> bool {
            self.v.type_text(&mut self.b, &mut self.hl, x, &self.o)
        }
        fn erase(&mut self, e: Erase) -> bool {
            self.v.erase(&mut self.b, &mut self.hl, e, &self.o)
        }
        fn newline(&mut self) -> bool {
            self.v.newline(&mut self.b, &mut self.hl, &self.o)
        }
        fn tab(&mut self) -> bool {
            self.v.tab(&mut self.b, &mut self.hl, &self.o)
        }
        pub fn paste(&mut self, x: &str) -> bool {
            self.v.paste(&mut self.b, &mut self.hl, x).is_ok()
        }
    }

    #[test]
    fn editing_table() {
        use Command::*;
        type Op = fn(&mut T) -> bool;
        let cases: &[(&str, Op, &str)] = &[
            ("a|b|", |t| t.typed("ş"), "aş|bş|"),
            ("|a[bc]|d", |t| t.typed("x"), "x|ax|d"),
            ("  a|b", |t| t.newline(), "  a\n  |b"),
            (" | a", |t| t.newline(), " \n | a"),
            ("a\r\n|b", |t| t.erase(Erase::Left), "a|b"),
            ("a|\r\nb", |t| t.erase(Erase::Right), "a|b"),
            ("ae\u{301}|", |t| t.erase(Erase::Left), "a|"),
            ("foo ba|r|", |t| t.erase(Erase::WordLeft), "foo |"),
            ("|foo bar", |t| t.erase(Erase::WordRight), "|bar"),
            ("a\nb c|d", |t| t.erase(Erase::LineLeft), "a\n|d"),
            ("a\n|d", |t| t.erase(Erase::LineLeft), "a|d"),
            ("ab|c", |t| t.tab(), "ab  |c"),
            ("[a\n\nb\n]c", |t| t.tab(), "[    a\n\n    b\n]c"),
            ("      a|\n", |t| t.exec(Outdent), "  a|\n"),
            (" \ta|", |t| t.exec(Outdent), "a|"),
            ("|a", |t| t.exec(Indent), "    |a"),
            ("a|b|", |t| t.paste("1\r\n2\r\n"), "a1|b2|"),
            ("a|b|", |t| t.paste("xy"), "axy|bxy|"),
            ("a\nb|b\nc", |t| t.exec(Cut), "a\n|c"),
            (
                "ab|\nc\nabcd",
                |t| t.exec(AddCaretBelow) | t.exec(AddCaretBelow),
                "ab|\nc|\nab|cd",
            ),
            ("a\nb|", |t| t.exec(AddCaretAbove), "a|\nb|"),
            (
                "fo|o foo xfoo",
                |t| (0..4).any(|_| t.exec(SelectNextOccurrence)),
                "[foo] [foo] x[foo]",
            ),
            ("x|(a(b))", |t| t.exec(MatchingBracket), "x(a(b)|)"),
            ("|ab", |t| t.exec(SelectAll), "[ab]"),
            ("a|b|c", |t| t.exec(SingleCaret), "ab|c"),
        ];
        for (from, op, want) in cases {
            let mut t = t(from);
            // Seçim aynı imleçle çakışıyorsa gösterim birleşmiş olandır.
            let (shown, before) = (t.show(), t.text());
            op(&mut t);
            assert_eq!(t.show(), *want, "{from:?}");
            if t.text() != before {
                assert!(t.exec(Undo));
                assert_eq!(t.show(), shown, "geri al {from:?}");
                assert!(t.exec(Redo));
                assert_eq!(t.show(), *want, "yinele {from:?}");
            }
        }
    }

    #[test]
    fn pairs_close_themselves() {
        type Op = fn(&mut T) -> bool;
        let cases: &[(&str, Op, &str)] = &[
            ("a|b|", |t| t.typed("("), "a(|b(|"),
            ("a|\nb|", |t| t.typed("("), "a(|)\nb(|)"),
            ("f(|)", |t| t.typed(")"), "f()|"),
            ("f(g(x|)", |t| t.typed(")"), "f(g(x)|)"),
            ("|", |t| t.typed("\""), "\"|\""),
            ("\"a|\"", |t| t.typed("\""), "\"a\"|"),
            ("Ali|", |t| t.typed("'"), "Ali'|"),
            ("ş|", |t| t.typed("'"), "ş'|"),
            ("|abc", |t| t.typed("("), "(|abc"),
            ("({|})", |t| t.erase(Erase::Left), "(|)"),
            ("(a|)", |t| t.erase(Erase::Left), "(|)"),
            ("  {|}", |t| t.newline(), "  {\n      |\n  }"),
            ("\"|\"", |t| t.newline(), "\"\n|\""),
        ];
        for (from, op, want) in cases {
            let mut t = t(from);
            t.o.auto_close = true;
            op(&mut t);
            assert_eq!(t.show(), *want, "{from:?}");
        }
        // Bitişik seçimler de ayrı ayrı sarılır.
        let mut t = t("ab c");
        t.o.auto_close = true;
        let sel = |a, b| Selection { anchor: a, head: b };
        t.v.set_selections(vec![sel(0, 1), sel(1, 2)]);
        t.typed("(");
        assert_eq!(t.show(), "([a])([b]) c");
        // Girinti istenmezse yeni satır baştan başlar.
        let mut t = self::t("  a|");
        t.o.auto_indent = false;
        t.newline();
        assert_eq!(t.show(), "  a\n|");
    }

    #[test]
    fn typing_is_one_undo_step() {
        let mut a = t("|");
        "merhaba".chars().for_each(|c| _ = a.typed(&c.to_string()));
        a.newline();
        "xy".chars().for_each(|c| _ = a.typed(&c.to_string()));
        a.erase(Erase::Left);
        a.erase(Erase::Left);
        let mut seen = vec![];
        while a.exec(Command::Undo) {
            seen.push(a.text());
        }
        assert_eq!(seen, ["merhaba\nxy", "merhaba\n", "merhaba", ""]);
    }

    #[test]
    fn huge_indent_is_deferred() {
        for (text, all, want) in [
            ("ab\n".repeat(400_000), true, Some(Command::Indent)),
            ("\t\n".repeat(60_000), true, Some(Command::Outdent)),
            ("ab\n".repeat(400_000), false, None),
            ("ab\n".repeat(30_000), true, None),
        ] {
            let mut a = t("|");
            a.b = Buffer::from_bytes(text.clone().into_bytes());
            if all {
                a.exec(Command::SelectAll);
            }
            let cmd = want.unwrap_or(Command::Indent);
            assert_eq!(a.exec(cmd), want.is_none());
            assert_eq!(a.v.take_deferred(), want);
            assert_eq!(a.v.take_deferred(), None);
            assert_eq!(a.b.can_undo(), want.is_none());
            assert_eq!(a.text() == text, want.is_some());
        }
    }

    #[test]
    fn outdent_without_indentation_is_a_no_op() {
        let mut a = t("|");
        a.b = Buffer::from_bytes("a\n\n".repeat(20_000).into_bytes());
        a.exec(Command::SelectAll);
        let rev = a.b.snapshot().revision();
        let time = std::time::Instant::now();
        assert!(!a.exec(Command::Outdent));
        assert!(time.elapsed().as_millis() < 50, "{:?}", time.elapsed());
        assert!(!a.b.can_undo() && a.v.take_deferred().is_none());
        assert_eq!(a.b.snapshot().revision(), rev);
    }

    #[test]
    fn edit_log_is_optional_and_light() {
        let mut a = t("ab|\ncd|");
        a.typed("x");
        assert!(a.v.take_edits().is_empty() && a.v.state.log.is_none());
        a.v.track_edits(true);
        a.exec(Command::ToggleBookmark);
        let (mut full, mut light) = (a.v.clone(), a.v.clone());
        a.paste("uzun\nmetin\n");
        a.exec(Command::Undo);
        a.exec(Command::Redo);
        let steps = a.v.clone().take_edits();
        let spans = a.v.take_edit_spans();
        assert!(a.v.take_edits().is_empty());
        assert_eq!(steps[0][1].insert, b"metin");
        assert_eq!(
            (steps[1][0].insert.len(), steps[2][0].insert.as_slice()),
            (0, &b"uzun"[..])
        );
        assert_eq!(spans[0][1].inserted, 5);
        steps.iter().for_each(|e| full.rebase(e));
        spans.iter().for_each(|e| light.rebase_spans(e));
        assert_eq!(full.selections(), light.selections());
        assert_eq!(full.bookmarks(), light.bookmarks());
        a.v.track_edits(false);
        a.typed("y");
        assert!(a.v.take_edit_spans().is_empty());
    }

    #[test]
    fn overwrite_and_read_only() {
        let mut a = t("a|bc\n");
        a.v.state.overwrite = true;
        (0..3).for_each(|_| _ = a.typed("x"));
        assert_eq!(a.show(), "axxx|\n");
        let mut a = t("a|b");
        a.o.read_only = true;
        assert!(!a.exec(Command::Cut) && !a.exec(Command::Indent) && !a.exec(Command::Undo));
        assert_eq!(a.show(), "a|b");
    }

    #[test]
    fn primary_is_last_added() {
        let mut a = t("abcdefghijk|");
        a.v.set_selections(vec![Selection::caret(9), Selection::caret(2)]);
        assert_eq!((a.v.primary().head, a.v.selections()[1].head), (2, 9));
        a.typed("X");
        assert_eq!(a.v.primary().head, 3);
        a.exec(Command::Undo);
        assert_eq!(a.v.primary().head, 2);
    }

    #[test]
    fn bookmarks_and_rebase() {
        let mut a = t("a\nb|\nc\nd");
        a.exec(Command::ToggleBookmark);
        a.v.set_selections(vec![Selection::caret(6)]);
        a.exec(Command::ToggleBookmark);
        a.exec(Command::NextBookmark);
        assert_eq!(a.v.primary().head, 2);
        a.exec(Command::PrevBookmark);
        assert_eq!(a.v.primary().head, 6);
        let mut other = a.v.clone();
        a.v.track_edits(true);
        a.v.set_selections(vec![Selection::caret(0)]);
        a.typed("xx");
        a.exec(Command::Undo);
        a.exec(Command::Redo);
        let steps = a.v.take_edits();
        assert_eq!(steps.len(), 3);
        steps.iter().for_each(|e| other.rebase(e));
        assert_eq!((a.v.bookmarks(), other.bookmarks()), (&[4, 8][..], &[4, 8][..]));
        assert_eq!(other.primary().head, 8);
        a.exec(Command::ClearBookmarks);
        assert!(a.v.bookmarks().is_empty());
    }

    #[test]
    fn caret_column_counts_tabs_and_wide() {
        let mut a = t("x\n\ta漢b|");
        assert_eq!(a.v.caret_position(&a.b, 4), (1, 8));
        a.v.go_to_line(&a.b, 99);
        assert_eq!(a.v.caret_position(&a.b, 4), (1, 0));
    }

    #[derive(Clone, Debug)]
    enum Op {
        Type(String),
        Erase(Erase),
        Newline,
        Tab,
        Paste(String),
        Exec(Command),
        Carets(Vec<(usize, usize)>),
    }

    fn op() -> impl Strategy<Value = Op> {
        use Command::*;
        let commands = vec![
            Undo,
            Redo,
            Cut,
            SelectAll,
            Indent,
            Outdent,
            AddCaretAbove,
            AddCaretBelow,
            SelectNextOccurrence,
            SingleCaret,
            MatchingBracket,
            ToggleBookmark,
            NextBookmark,
        ];
        let erase = vec![
            Erase::Left,
            Erase::Right,
            Erase::WordLeft,
            Erase::WordRight,
            Erase::LineLeft,
        ];
        prop_oneof![
            prop::sample::select(vec!["a", " ", "é", "\u{301}", "漢", "👍", "("])
                .prop_map(|s| Op::Type(s.into())),
            prop::sample::select(erase).prop_map(Op::Erase),
            Just(Op::Newline),
            Just(Op::Tab),
            "[a\r\n]{0,5}".prop_map(Op::Paste),
            prop::sample::select(commands).prop_map(Op::Exec),
            prop::collection::vec((0usize..60, 0usize..60), 1..5).prop_map(Op::Carets),
        ]
    }

    thread_local!(static CTX: egui::Context = egui::Context::default());

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(150))]
        #[test]
        fn invariants_hold(start in "[ab \t\r\né漢(]{0,30}", ops in prop::collection::vec(op(), 1..25)) {
            let mut a = t("|");
            // Yazı tipi kurulumu pahalı; bağlam paylaşılır.
            a.ctx = CTX.with(Clone::clone);
            a.b = Buffer::from_bytes(start.clone().into_bytes());
            a.o.eol = Eol::CrLf;
            for op in ops {
                let before = a.text();
                let changed = match &op {
                    Op::Type(s) => a.typed(s),
                    Op::Erase(e) => a.erase(*e),
                    Op::Newline => a.newline(),
                    Op::Tab => a.tab(),
                    Op::Paste(s) => a.paste(s),
                    Op::Exec(c) => a.exec(*c),
                    Op::Carets(v) => {
                        let v = v.iter().map(|(a, h)| Selection { anchor: *a, head: *h }).collect();
                        a.v.set_selections(v);
                        a.v.check(&a.b.snapshot());
                        false
                    }
                };
                prop_assert!(changed || before == a.text());
                let s = a.b.snapshot();
                for w in a.v.selections().windows(2) {
                    prop_assert!(w[0].range().end <= w[1].range().start && w[0] != w[1], "{:?}", op);
                }
                for x in a.v.selections() {
                    prop_assert_eq!(nav::snap(&s, x.anchor), x.anchor, "{:?}", &op);
                    prop_assert_eq!(nav::snap(&s, x.head), x.head, "{:?}", &op);
                }
                prop_assert!(a.v.bookmarks().is_sorted());
            }
            while a.exec(Command::Undo) {}
            prop_assert_eq!(a.text(), start);
        }
    }
}
