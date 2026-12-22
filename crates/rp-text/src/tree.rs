//! Kalıcı (paylaşımlı) piece tree. Yaprakları parça dizisi olan AVL ağacı;
//! düğümler bayt ve satır sonu toplamlarını taşır.

use crate::adds::AddStore;
use crate::source::{Source, count_newlines};
use std::ops::Range;
use std::sync::Arc;

/// Yaprak başına en çok parça.
const LEAF_MAX: usize = 32;
/// Eklenen metin parçasının üst sınırı; satır sayımını sınırlı tutar.
pub(crate) const PIECE_MAX: usize = 64 * 1024;

const ADDED: usize = 1 << (usize::BITS - 1);

#[derive(Clone, Copy)]
pub(crate) struct Piece {
    /// En üst bit: eklenen metin deposu. Kalanı kaynak ofseti.
    tagged: usize,
    len: usize,
    newlines: usize,
}

impl Piece {
    pub fn added(off: usize, len: usize, newlines: usize) -> Self {
        Self {
            tagged: off | ADDED,
            len,
            newlines,
        }
    }
    fn is_added(&self) -> bool {
        self.tagged & ADDED != 0
    }
    fn off(&self) -> usize {
        self.tagged & !ADDED
    }
}

/// Parçaların gösterdiği içerik.
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub src: &'a Source,
    pub adds: &'a AddStore,
}

impl<'a> Ctx<'a> {
    fn slice(&self, p: &Piece, r: Range<usize>) -> &'a [u8] {
        if p.is_added() {
            self.adds.get(p.off() + r.start, r.len())
        } else {
            &self.src.bytes()[p.off() + r.start..p.off() + r.end]
        }
    }
    fn count(&self, p: &Piece, r: Range<usize>) -> usize {
        if r.start == 0 && r.end == p.len {
            p.newlines
        } else if p.is_added() {
            count_newlines(self.slice(p, r))
        } else {
            self.src.count(p.off() + r.start, p.off() + r.end)
        }
    }
    fn sub(&self, p: &Piece, r: Range<usize>) -> Piece {
        Piece {
            tagged: p.tagged + r.start,
            len: r.len(),
            newlines: self.count(p, r),
        }
    }
    /// Parçadaki `k`. (1 tabanlı) satır sonundan sonraki yer.
    fn select(&self, p: &Piece, k: usize) -> usize {
        if p.is_added() {
            let nth = memchr::memchr_iter(b'\n', self.slice(p, 0..p.len)).nth(k - 1);
            nth.expect("parça satır sayısı uyumsuz") + 1
        } else {
            // Dosya dışarıdan değiştiyse sonuç parçanın dışına düşebilir.
            let at = self.src.select(self.src.rank(p.off()) + k);
            at.saturating_sub(p.off()).min(p.len)
        }
    }
    /// Parçanın ilk `n` baytındaki satır sonu sayısı; `select` ile tutarlıdır.
    fn rank(&self, p: &Piece, n: usize) -> usize {
        if p.is_added() {
            return count_newlines(self.slice(p, 0..n));
        }
        let from = self.src.rank(p.off());
        let to = self.src.rank(p.off() + n);
        to.saturating_sub(from).min(p.newlines)
    }
}

enum Kind {
    Leaf(Box<[Piece]>),
    Inner(Arc<Node>, Arc<Node>),
}

pub(crate) struct Node {
    pub bytes: usize,
    pub newlines: usize,
    height: u8,
    kind: Kind,
}

pub(crate) type Tree = Option<Arc<Node>>;

/// `start..end` aralığını `ins` parçalarıyla değiştirir (`ins`: ortak parça dizisindeki aralık).
pub(crate) struct Op {
    pub start: usize,
    pub end: usize,
    pub ins: Range<usize>,
}

/// Tüm kaynağı tek parça olarak gösteren ağaç.
pub(crate) fn whole(src: &Source) -> Tree {
    let len = src.bytes().len();
    build(&[Piece {
        tagged: 0,
        len,
        newlines: src.rank(len),
    }])
}

fn leaf(pieces: Box<[Piece]>) -> Arc<Node> {
    Arc::new(Node {
        bytes: pieces.iter().map(|p| p.len).sum(),
        newlines: pieces.iter().map(|p| p.newlines).sum(),
        height: 0,
        kind: Kind::Leaf(pieces),
    })
}

fn inner(l: Arc<Node>, r: Arc<Node>) -> Arc<Node> {
    Arc::new(Node {
        bytes: l.bytes + r.bytes,
        newlines: l.newlines + r.newlines,
        height: l.height.max(r.height) + 1,
        kind: Kind::Inner(l, r),
    })
}

fn build(pieces: &[Piece]) -> Tree {
    fn go(p: &[Piece]) -> Arc<Node> {
        if p.len() <= LEAF_MAX {
            return leaf(p.into());
        }
        let (l, r) = p.split_at(p.len() / 2);
        inner(go(l), go(r))
    }
    match pieces {
        [] | [Piece { len: 0, .. }] => None,
        _ => Some(go(pieces)),
    }
}

fn push(out: &mut Vec<Piece>, p: Piece) {
    if p.len == 0 {
        return;
    }
    // Ardışık yazmada yeni parça açmak yerine son parça uzatılır.
    if let Some(last) = out.last_mut()
        && last.tagged + last.len == p.tagged
        && (!p.is_added() || (last.len + p.len <= PIECE_MAX && AddStore::contiguous(p.off())))
    {
        last.len += p.len;
        last.newlines += p.newlines;
        return;
    }
    out.push(p);
}

fn children(n: &Node) -> (&Arc<Node>, &Arc<Node>) {
    match &n.kind {
        Kind::Inner(l, r) => (l, r),
        Kind::Leaf(_) => unreachable!("yaprağın çocuğu yok"),
    }
}

/// Yükseklik farkı en çok 2 olan iki ağacı dengeli birleştirir.
fn balance(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
    if b.height > a.height + 1 {
        let (bl, br) = children(&b);
        if bl.height > br.height {
            let (x, y) = children(bl);
            return inner(inner(a, x.clone()), inner(y.clone(), br.clone()));
        }
        return inner(inner(a, bl.clone()), br.clone());
    }
    if a.height > b.height + 1 {
        let (al, ar) = children(&a);
        if ar.height > al.height {
            let (x, y) = children(ar);
            return inner(inner(al.clone(), x.clone()), inner(y.clone(), b));
        }
        return inner(al.clone(), inner(ar.clone(), b));
    }
    inner(a, b)
}

fn concat(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
    if let (Kind::Leaf(x), Kind::Leaf(y)) = (&a.kind, &b.kind)
        && x.len() + y.len() <= LEAF_MAX
    {
        let mut v = Vec::with_capacity(x.len() + y.len());
        v.extend_from_slice(x);
        y.iter().for_each(|p| push(&mut v, *p));
        return leaf(v.into());
    }
    if a.height > b.height + 1 {
        let (l, r) = children(&a);
        return balance(l.clone(), concat(r.clone(), b));
    }
    if b.height > a.height + 1 {
        let (l, r) = children(&b);
        return balance(concat(a, l.clone()), r.clone());
    }
    inner(a, b)
}

/// Sıralı ve çakışmasız işlemleri tek geçişte uygular. Dokunulmayan alt ağaçlar paylaşılır;
/// maliyet `k` işlem için yaklaşık O(k log n), toplu değiştirmede O(n + k).
pub(crate) fn apply(cx: Ctx, tree: &Tree, ops: &[Op], ins: &[Piece]) -> Tree {
    match tree {
        Some(root) => {
            let forks = if ops.len() < PAR_MIN { 0 } else { threads().ilog2() };
            apply_node(cx, root, 0, ops, ins, false, forks)
        }
        None => {
            let mut out = Vec::new();
            for op in ops {
                ins[op.ins.clone()].iter().for_each(|p| push(&mut out, *p));
            }
            build(&out)
        }
    }
}

/// Bu sayıdan az değişiklik paralel işlenmeye değmez.
pub(crate) const PAR_MIN: usize = 32 * 1024;

/// Toplu işlerde kullanılacak iş parçacığı sayısı.
pub(crate) fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(8)
}

/// Yaprağı `at` (yaprak içi, uçlar hariç) konumundan ikiye böler.
fn split_leaf(cx: Ctx, pieces: &[Piece], at: usize) -> (Arc<Node>, Arc<Node>) {
    let (mut i, mut start) = (0, 0);
    while start + pieces[i].len <= at {
        start += pieces[i].len;
        i += 1;
    }
    let (mut l, mut r) = (pieces[..i].to_vec(), Vec::with_capacity(pieces.len() - i));
    let p = &pieces[i];
    push(&mut l, cx.sub(p, 0..at - start));
    r.push(cx.sub(p, at - start..p.len));
    r.extend_from_slice(&pieces[i + 1..]);
    (leaf(l.into()), leaf(r.into()))
}

/// `forks`: bundan sonra kaç düzey daha iki iş parçacığına bölünebileceği.
/// `skip`: `base` veya öncesinde başlayan işlemin metni soldaki komşuya zaten eklendi.
fn apply_node(
    cx: Ctx,
    node: &Arc<Node>,
    base: usize,
    ops: &[Op],
    ins: &[Piece],
    skip: bool,
    forks: u32,
) -> Tree {
    let end = base + node.bytes;
    if ops.is_empty() {
        return Some(node.clone());
    }
    if let [op] = ops
        && op.start <= base
        && op.end >= end
    {
        return if skip { None } else { build(&ins[op.ins.clone()]) };
    }
    let halves;
    let (children, pieces) = match &node.kind {
        Kind::Inner(l, r) => (Some((l, r)), &[][..]),
        Kind::Leaf(pieces) => {
            // Az parçalı büyük belgede tüm işlemler tek yaprağa düşer; paralel işlemek için bölünür.
            let at = ops[ops.len() / 2].start;
            if forks > 0 && ops.len() >= PAR_MIN && base < at && at < end {
                halves = split_leaf(cx, pieces, at - base);
                (Some((&halves.0, &halves.1)), &[][..])
            } else {
                (None, &pieces[..])
            }
        }
    };
    if let Some((l, r)) = children {
        let mid = base + l.bytes;
        let left = &ops[..ops.partition_point(|o| o.start <= mid)];
        let right = &ops[ops.partition_point(|o| o.end <= mid)..];
        let fork = forks > 0 && left.len().min(right.len()) >= PAR_MIN / 2;
        let forks = forks - u32::from(fork);
        let do_left = || apply_node(cx, l, base, left, ins, skip, forks);
        let do_right = || apply_node(cx, r, mid, right, ins, true, forks);
        let (nl, nr) = if fork {
            join(do_left, do_right)
        } else {
            (do_left(), do_right())
        };
        return match (nl, nr) {
            (Some(a), Some(b)) => Some(concat(a, b)),
            (a, b) => a.or(b),
        };
    }
    let mut out = Vec::with_capacity(pieces.len() + 2 * ops.len());
    // (parça sırası, parça başlangıcı) imleci; `to` konumuna ilerler, istenirse kopyalar.
    let (mut i, mut start, mut pos) = (0, base, base);
    let mut advance = |out: &mut Vec<Piece>, to: usize, keep: bool| {
        while pos < to {
            let p = &pieces[i];
            let stop = to.min(start + p.len);
            if keep {
                push(out, cx.sub(p, pos - start..stop - start));
            }
            pos = stop;
            if pos == start + p.len {
                start = pos;
                i += 1;
            }
        }
    };
    for op in ops {
        advance(&mut out, op.start.clamp(base, end), true);
        if !(skip && op.start <= base) {
            ins[op.ins.clone()].iter().for_each(|p| push(&mut out, *p));
        }
        advance(&mut out, op.end.min(end), false);
    }
    advance(&mut out, end, true);
    build(&out)
}

/// İki işi paralel yürütür; iş parçacığı açılamazsa sırayla.
fn join<T: Send>(a: impl FnOnce() -> T, b: impl Fn() -> T + Sync) -> (T, T) {
    std::thread::scope(|s| {
        let other = std::thread::Builder::new().spawn_scoped(s, &b);
        let a = a();
        let b = match other {
            Ok(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
            Err(_) => b(),
        };
        (a, b)
    })
}

/// `[0, offset)` içindeki satır sonu sayısı.
pub(crate) fn newlines_before(cx: Ctx, tree: &Tree, mut offset: usize) -> usize {
    let Some(mut node) = tree.as_ref() else {
        return 0;
    };
    if offset >= node.bytes {
        return node.newlines;
    }
    let mut total = 0;
    loop {
        match &node.kind {
            Kind::Inner(l, r) => {
                if offset < l.bytes {
                    node = l;
                } else {
                    offset -= l.bytes;
                    total += l.newlines;
                    node = r;
                }
            }
            Kind::Leaf(pieces) => {
                for p in pieces {
                    if offset < p.len {
                        return total + cx.rank(p, offset);
                    }
                    offset -= p.len;
                    total += p.newlines;
                }
                return total;
            }
        }
    }
}

/// `k`. (1 tabanlı) satır sonundan sonraki ofset.
pub(crate) fn after_newline(cx: Ctx, tree: &Tree, mut k: usize) -> Option<usize> {
    let mut node = tree.as_ref().filter(|n| k <= n.newlines)?;
    let mut base = 0;
    loop {
        match &node.kind {
            Kind::Inner(l, r) => {
                if k <= l.newlines {
                    node = l;
                } else {
                    k -= l.newlines;
                    base += l.bytes;
                    node = r;
                }
            }
            Kind::Leaf(pieces) => {
                for p in pieces {
                    if k <= p.newlines {
                        return Some(base + cx.select(p, k));
                    }
                    k -= p.newlines;
                    base += p.len;
                }
                return None;
            }
        }
    }
}

/// Aralığın parçaları; tembel ve kopyasız.
pub(crate) struct Chunks<'a> {
    cx: Ctx<'a>,
    stack: Vec<&'a Node>,
    pieces: &'a [Piece],
    /// Sıradaki parçada atlanacak bayt.
    skip: usize,
    remaining: usize,
}

/// Aralık belge sınırları içinde olmalı.
pub(crate) fn chunks<'a>(cx: Ctx<'a>, tree: &'a Tree, range: Range<usize>) -> Chunks<'a> {
    let mut it = Chunks {
        cx,
        stack: Vec::new(),
        pieces: &[],
        skip: range.start,
        remaining: range.len(),
    };
    if range.is_empty() {
        return it;
    }
    let Some(mut node) = tree.as_deref() else {
        return it;
    };
    loop {
        match &node.kind {
            Kind::Inner(l, r) => {
                if it.skip < l.bytes {
                    it.stack.push(r);
                    node = l;
                } else {
                    it.skip -= l.bytes;
                    node = r;
                }
            }
            Kind::Leaf(pieces) => {
                it.pieces = pieces;
                while let [p, rest @ ..] = it.pieces
                    && it.skip >= p.len
                {
                    it.skip -= p.len;
                    it.pieces = rest;
                }
                return it;
            }
        }
    }
}

impl<'a> Iterator for Chunks<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        while self.remaining > 0 {
            if let [p, rest @ ..] = self.pieces {
                self.pieces = rest;
                let from = std::mem::take(&mut self.skip);
                let n = (p.len - from).min(self.remaining);
                self.remaining -= n;
                return Some(self.cx.slice(p, from..from + n));
            }
            match &self.stack.pop()?.kind {
                Kind::Leaf(pieces) => self.pieces = pieces,
                Kind::Inner(l, r) => {
                    self.stack.push(r);
                    self.stack.push(l);
                }
            }
        }
        None
    }
}

#[cfg(test)]
pub(crate) fn check(tree: &Tree) -> usize {
    fn go(n: &Node) -> usize {
        match &n.kind {
            Kind::Leaf(p) => {
                assert!(!p.is_empty() && p.len() <= LEAF_MAX);
                assert!(p.iter().all(|p| p.len > 0));
                assert_eq!(n.bytes, p.iter().map(|p| p.len).sum::<usize>());
                p.len()
            }
            Kind::Inner(l, r) => {
                assert!(l.height.abs_diff(r.height) <= 1, "denge bozuk");
                assert_eq!(n.height, l.height.max(r.height) + 1);
                assert_eq!(n.bytes, l.bytes + r.bytes);
                go(l) + go(r)
            }
        }
    }
    tree.as_deref().map_or(0, go)
}
