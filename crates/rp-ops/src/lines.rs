//! Satırların tamamını taşıyan, silen, çoğaltan ve sıralayan işlemler.
use crate::OpContext;
use crate::map::Mapper;
use rp_text::{Edit, Eol, Selection, Snapshot};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;

pub(crate) type Outcome = (Vec<Edit>, Vec<Selection>);

/// Satır numarası aralığı, iki uç dahil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    first: usize,
    last: usize,
}

pub(crate) fn eol_bytes(eol: Eol) -> &'static [u8] {
    match eol {
        Eol::CrLf => b"\r\n",
        Eol::Lf | Eol::Cr => b"\n",
    }
}

pub(crate) fn is_blank(content: &[u8]) -> bool {
    content.iter().all(|&b| is_space(b))
}

pub(crate) fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0B | 0x0C)
}

pub(crate) fn indent_len(content: &[u8]) -> usize {
    content
        .iter()
        .position(|&b| !is_space(b))
        .unwrap_or(content.len())
}

pub(crate) fn delete_edit(range: Range<usize>) -> Edit {
    Edit {
        range,
        insert: vec![],
    }
}

/// Aralıktaki satırları sırayla verir: başlangıç, içerik, satır sonu uzunluğu (0, 1, 2).
/// Sondaki boş satır verilmez.
pub(crate) fn visit(s: &Snapshot, range: Range<usize>, f: &mut dyn FnMut(usize, &[u8], usize)) {
    visit_chunks(s.chunks(range.clone()), range.start, f);
}

pub(crate) fn visit_chunks<'a>(
    chunks: impl Iterator<Item = &'a [u8]>,
    mut start: usize,
    f: &mut dyn FnMut(usize, &[u8], usize),
) {
    // Parça sınırını aşan satırın biriken bölümü.
    let mut carry: Vec<u8> = vec![];
    let mut emit = |start: usize, line: &[u8]| {
        let eol = if line.ends_with(b"\r\n") {
            2
        } else {
            usize::from(line.ends_with(b"\n"))
        };
        f(start, &line[..line.len() - eol], eol);
    };
    for chunk in chunks {
        let mut from = 0;
        for nl in memchr::memchr_iter(b'\n', chunk) {
            let piece = &chunk[from..=nl];
            from = nl + 1;
            let len = carry.len() + piece.len();
            if carry.is_empty() {
                emit(start, piece);
            } else {
                carry.extend_from_slice(piece);
                emit(start, &carry);
                carry.clear();
            }
            start += len;
        }
        carry.extend_from_slice(&chunk[from..]);
    }
    if !carry.is_empty() {
        emit(start, &carry);
    }
}

/// `\n` sonrasındaki boş satır hariç satır sayısı.
fn real_count(s: &Snapshot) -> usize {
    let n = s.line_count();
    if s.line_start(n - 1) == Some(s.len()) {
        n - 1
    } else {
        n
    }
}

fn start_of(s: &Snapshot, line: usize) -> usize {
    s.line_start(line).unwrap_or(s.len())
}

fn bytes_of(s: &Snapshot, b: Block) -> Range<usize> {
    start_of(s, b.first)..start_of(s, b.last + 1)
}

/// Seçimin kapsadığı satırlar. Sonraki satırın başında biten seçim o satırı kapsamaz.
fn block_of(s: &Snapshot, x: &Selection) -> Block {
    let r = x.range();
    let first = s.line_of(r.start);
    let mut last = s.line_of(r.end);
    if last > first && s.line_start(last) == Some(r.end) {
        last -= 1;
    }
    Block { first, last }
}

/// Sıralar, `gap` satır uzaklığa kadar olanları birleştirir.
fn merge(mut blocks: Vec<Block>, gap: usize) -> Vec<Block> {
    blocks.sort_by_key(|b| (b.first, b.last));
    let mut out: Vec<Block> = vec![];
    for b in blocks {
        match out.last_mut() {
            Some(p) if b.first <= p.last + gap => p.last = p.last.max(b.last),
            _ => out.push(b),
        }
    }
    out
}

/// Seçimlerin gerçek satır blokları.
fn blocks(s: &Snapshot, sels: &[Selection], gap: usize) -> Vec<Block> {
    let n = real_count(s);
    let v = sels
        .iter()
        .map(|x| block_of(s, x))
        .filter(|b| b.first < n)
        .map(|b| Block {
            last: b.last.min(n - 1),
            ..b
        })
        .collect();
    merge(v, gap)
}

/// Seçimlerin satırları, bayt aralığı olarak.
pub(crate) fn line_scopes(s: &Snapshot, sels: &[Selection]) -> Vec<Range<usize>> {
    blocks(s, sels, 0).into_iter().map(|b| bytes_of(s, b)).collect()
}

/// Blok işlemlerinin kapsamı: boş olmayan seçimlerin satırları, yoksa tüm belge.
pub(crate) fn scopes(s: &Snapshot, sels: &[Selection]) -> Vec<Range<usize>> {
    let picked: Vec<_> = sels.iter().filter(|x| !x.is_empty()).copied().collect();
    if picked.is_empty() {
        std::iter::once(0..s.len()).collect()
    } else {
        line_scopes(s, &picked)
    }
}

/// `start` satırından önceki satırın içerik sonu; `start > 0` olmalı.
fn prev_content_end(s: &Snapshot, start: usize) -> usize {
    let crlf = start >= 2 && s.byte_at(start - 2) == Some(b'\r');
    start - 1 - usize::from(crlf)
}

fn ends_with_newline(s: &Snapshot) -> bool {
    !s.is_empty() && s.byte_at(s.len() - 1) == Some(b'\n')
}

pub(crate) fn duplicate(s: &Snapshot, sels: &[Selection], ctx: &OpContext) -> Outcome {
    let blocks = blocks(s, sels, 0);
    let edits: Vec<Edit> = blocks
        .iter()
        .map(|&b| {
            let r = bytes_of(s, b);
            let mut insert = vec![];
            if r.end == s.len() && !ends_with_newline(s) {
                insert.extend_from_slice(eol_bytes(ctx.eol));
            }
            insert.extend_from_slice(&s.read(r.clone()));
            Edit {
                range: r.end..r.end,
                insert,
            }
        })
        .collect();
    // Seçim özgün satırda kalır: yalnız kendinden önceki bloklar kadar kayar.
    let map = Mapper::new(&edits);
    let sels = sels
        .iter()
        .map(|x| {
            let r = x.range();
            let line = start_of(s, s.line_of(r.start));
            let start = map.pos(line, true) + r.start - line;
            let end = start + r.len();
            if x.anchor <= x.head {
                Selection {
                    anchor: start,
                    head: end,
                }
            } else {
                Selection {
                    anchor: end,
                    head: start,
                }
            }
        })
        .collect();
    (edits, sels)
}

/// Bitişik aralıkları birleştirir. Satır sonuyla bitmeyen son satır siliniyorsa, kalan son
/// satırın satır sonu da silinir.
fn deletions(s: &Snapshot, ranges: impl IntoIterator<Item = Range<usize>>) -> Vec<Edit> {
    let mut edits: Vec<Edit> = vec![];
    for r in ranges {
        match edits.last_mut() {
            Some(p) if p.range.end == r.start => p.range.end = r.end,
            _ => edits.push(delete_edit(r)),
        }
    }
    if let Some(e) = edits.last_mut()
        && e.range.end == s.len()
        && e.range.start > 0
        && !ends_with_newline(s)
    {
        e.range.start = prev_content_end(s, e.range.start);
    }
    edits
}

pub(crate) fn delete(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let blocks = blocks(s, sels, 1);
    let edits = deletions(s, blocks.iter().map(|&b| bytes_of(s, b)));
    let map = Mapper::new(&edits);
    let sels = sels
        .iter()
        .map(|x| {
            let line = block_of(s, x).first;
            let Some(b) = blocks.iter().find(|b| (b.first..=b.last).contains(&line)) else {
                return Selection::caret(map.pos(x.head, false));
            };
            // Silinen bloğun yerine gelen satırın başı; belge sonundaysa önceki satırın başı.
            let next = bytes_of(s, *b).end;
            let target = if next == s.len() && b.first > 0 && !ends_with_newline(s) {
                start_of(s, b.first - 1)
            } else {
                next
            };
            Selection::caret(map.pos(target, false))
        })
        .collect();
    (edits, sels)
}

pub(crate) fn move_up(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let blocks = blocks(s, sels, 1);
    let mut edits = vec![];
    for b in blocks.iter().filter(|b| b.first > 0) {
        let r = bytes_of(s, *b);
        let above = start_of(s, b.first - 1)..r.start;
        let line = s.read(above.clone());
        let insert = if r.end == s.len() && !ends_with_newline(s) {
            // Son satırın satır sonu yok: "p⏎B" yerine "B⏎p".
            let cut = prev_content_end(s, r.start) - above.start;
            [&line[cut..], &line[..cut]].concat()
        } else {
            line
        };
        edits.push(delete_edit(above));
        edits.push(Edit {
            range: r.end..r.end,
            insert,
        });
    }
    let sels = shift_with_block(s, sels, &blocks, |b| {
        if b.first == 0 {
            0
        } else {
            start_of(s, b.first - 1) as isize - start_of(s, b.first) as isize
        }
    });
    (edits, sels)
}

pub(crate) fn move_down(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let n = real_count(s);
    let blocks = blocks(s, sels, 1);
    let mut edits = vec![];
    for b in blocks.iter().filter(|b| b.last + 1 < n) {
        let r = bytes_of(s, *b);
        let below = r.end..start_of(s, b.last + 2);
        let mut insert = s.read(below.clone());
        let mut cut = below.clone();
        if below.end == s.len() && !ends_with_newline(s) {
            // "B⏎n" yerine "n⏎B".
            cut.start = prev_content_end(s, r.end);
            insert.extend_from_slice(&s.read(cut.start..r.end));
        }
        edits.push(Edit {
            range: r.start..r.start,
            insert,
        });
        edits.push(delete_edit(cut));
    }
    let sels = shift_with_block(s, sels, &blocks, |b| {
        if b.last + 1 >= n {
            return 0;
        }
        let r = bytes_of(s, b);
        let below = start_of(s, b.last + 2) - r.end;
        let eol = if start_of(s, b.last + 2) == s.len() && !ends_with_newline(s) {
            r.end - prev_content_end(s, r.end)
        } else {
            0
        };
        (below + eol) as isize
    });
    (edits, sels)
}

/// Taşıma belge uzunluğunu değiştirmez; her seçim yalnız kendi bloğuyla kayar.
fn shift_with_block(
    s: &Snapshot,
    sels: &[Selection],
    blocks: &[Block],
    delta: impl Fn(Block) -> isize,
) -> Vec<Selection> {
    sels.iter()
        .map(|x| {
            let line = block_of(s, x).first;
            let d = blocks
                .iter()
                .find(|b| (b.first..=b.last).contains(&line))
                .map_or(0, |&b| delta(b));
            let go = |p: usize| p.saturating_add_signed(d).min(s.len());
            Selection {
                anchor: go(x.anchor),
                head: go(x.head),
            }
        })
        .collect()
}

/// Satırları tek boşlukla birleştirir; tek satırlık blok sonraki satırı alır. Birleşme
/// yerindeki boşluklar ve aradaki boş satırlar atılır.
pub(crate) fn join(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let n = real_count(s);
    let spans = sels
        .iter()
        .map(|x| block_of(s, x))
        .map(|b| Block {
            first: b.first,
            last: b.last.max(b.first + 1).min(n.saturating_sub(1)),
        })
        .filter(|b| b.first < b.last)
        .collect();
    let mut edits = vec![];
    for b in merge(spans, 0) {
        // Son dolu içeriğin sonu ve oraya eklenecek ayraç.
        let mut tail: Option<(usize, &[u8])> = None;
        let mut end = 0;
        visit(s, bytes_of(s, b), &mut |start, line, _| {
            end = start + line.len();
            let filled = line.len() - line.iter().rev().take_while(|&&b| is_space(b)).count();
            match tail {
                None if filled == 0 => tail = Some((end, b"")),
                None => tail = Some((start + filled, b" ")),
                Some((from, sep)) if filled > 0 => {
                    edits.push(Edit {
                        range: from..start + indent_len(line),
                        insert: sep.to_vec(),
                    });
                    tail = Some((start + filled, b" "));
                }
                Some(_) => {}
            }
        });
        // Bloğun sonunda kalan boş satırlar.
        if let Some((from, _)) = tail
            && s.line_of(from) < b.last
        {
            edits.push(delete_edit(from..end));
        }
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// Bayt (Unicode kod noktası) sırası; büyük/küçük harf ayrı.
    Ascending,
    Descending,
    Natural,
    Reverse,
}

/// İçerikler yer değiştirir, satır sonları yerinde kalır; böylece karışık satır sonları ve
/// satır sonsuz son satır korunur.
pub(crate) fn reorder(s: &Snapshot, sels: &[Selection], order: Order) -> Outcome {
    let mut edits = vec![];
    let mut out = sels.to_vec();
    for scope in scopes(s, sels) {
        let data = s.read(scope.clone());
        let mut lines: Vec<Range<usize>> = vec![];
        visit(s, scope.clone(), &mut |start, line, _| {
            let start = start - scope.start;
            lines.push(start..start + line.len());
        });
        let text = |i: usize| &data[lines[i].clone()];
        // `perm[yeni] = eski`
        let mut perm: Vec<usize> = (0..lines.len()).collect();
        match order {
            Order::Ascending => perm.sort_by(|&a, &b| text(a).cmp(text(b))),
            Order::Descending => perm.sort_by(|&a, &b| text(b).cmp(text(a))),
            Order::Natural => perm.sort_by(|&a, &b| natural_cmp(text(a), text(b))),
            Order::Reverse => perm.reverse(),
        }
        let differs = |i: &usize| text(*i) != text(perm[*i]);
        let Some(lo) = (0..perm.len()).find(differs) else {
            continue;
        };
        let hi = (0..perm.len()).rev().find(differs).unwrap_or(lo);
        let range = lines[lo].start..lines[hi].end;
        let mut insert = Vec::with_capacity(range.len());
        for i in lo..=hi {
            insert.extend_from_slice(text(perm[i]));
            if i < hi {
                insert.extend_from_slice(&data[lines[i].end..lines[i + 1].start]);
            }
        }
        edits.push(Edit {
            range: scope.start + range.start..scope.start + range.end,
            insert,
        });

        let mut moved = vec![0; lines.len()];
        let mut shift = 0;
        for (new, &old) in perm.iter().enumerate() {
            moved[old] = scope.start + lines[new].start.saturating_add_signed(shift);
            shift += lines[old].len() as isize - lines[new].len() as isize;
        }
        for x in &mut out {
            let r = x.range();
            if r.start < scope.start || r.start > scope.end {
                continue;
            }
            if x.is_empty() {
                // İmleç kendi satırını izler.
                let at = r.start - scope.start;
                let i = lines.partition_point(|l| l.start <= at).max(1) - 1;
                if r.start < scope.end || at <= lines[i].end {
                    *x = Selection::caret(moved[i] + (at - lines[i].start).min(lines[i].len()));
                }
            } else if r.start < scope.end {
                // Seçim bloğun tamamına genişler, yönü korunur.
                let (anchor, head) = if x.anchor < x.head {
                    (scope.start, scope.end)
                } else {
                    (scope.end, scope.start)
                };
                *x = Selection { anchor, head };
            }
        }
    }
    (edits, out)
}

/// Rakam dizilerini sayı olarak karşılaştırır; eşitlikte bayt sırası belirler.
pub(crate) fn natural_cmp(a: &[u8], b: &[u8]) -> Ordering {
    let digits = |x: &[u8]| x.iter().take_while(|c| c.is_ascii_digit()).count();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (n, m) = (digits(&a[i..]), digits(&b[j..]));
        if n > 0 && m > 0 {
            let strip = |x: &[u8]| x.iter().take_while(|&&c| c == b'0').count();
            let x = &a[i..i + n];
            let y = &b[j..j + m];
            let (x, y) = (&x[strip(x)..], &y[strip(y)..]);
            let o = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if o.is_ne() {
                return o;
            }
            i += n;
            j += m;
        } else {
            let o = a[i].cmp(&b[j]);
            if o.is_ne() {
                return o;
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

/// Her kapsamda ilk görülen kalır; karşılaştırma bayt bayttır, satır sonu sayılmaz.
pub(crate) fn remove_duplicates(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let mut ranges = vec![];
    for scope in scopes(s, sels) {
        let mut seen: HashSet<Vec<u8>> = HashSet::new();
        visit(s, scope, &mut |start, line, eol| {
            if seen.contains(line) {
                ranges.push(start..start + line.len() + eol);
            } else {
                seen.insert(line.to_vec());
            }
        });
    }
    let edits = deletions(s, ranges);
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}

pub(crate) fn remove_empty(s: &Snapshot, sels: &[Selection]) -> Outcome {
    let mut ranges = vec![];
    for scope in scopes(s, sels) {
        visit(s, scope, &mut |start, line, eol| {
            if is_blank(line) {
                ranges.push(start..start + line.len() + eol);
            }
        });
    }
    let edits = deletions(s, ranges);
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}
