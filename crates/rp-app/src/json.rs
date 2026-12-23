//! JSON ağacı: belgenin tamamı tek dizide, ön sırayla tutulan düğümlere çevrilir.
use memchr::memchr2;
use rp_search::Cancel;
use std::ops::Range;

/// Daha büyük belge ağaç olarak gösterilmez; konumlar `u32` tutulur.
pub const MAX_BYTES: usize = 1 << 30;
const MAX_DEPTH: usize = 2000;
pub const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Object,
    Array,
    String,
    Number,
    /// `true`, `false`, `null` ve tanınmayan sözcükler.
    Word,
}

#[derive(Clone, Debug)]
pub struct Node {
    /// Anahtar varsa onun, yoksa değerin başı.
    pub at: u32,
    pub value: u32,
    pub end: u32,
    pub parent: u32,
    /// Alt ağaçtan sonraki düğüm.
    pub next: u32,
    pub children: u32,
    pub kind: Kind,
}

impl Node {
    pub fn is_open_kind(&self) -> bool {
        matches!(self.kind, Kind::Object | Kind::Array)
    }
    pub fn has_key(&self) -> bool {
        self.at != self.value
    }
    pub fn range(&self) -> Range<usize> {
        self.value as usize..self.end as usize
    }
}

/// Yolun bir adımı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Index(u32),
}

#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    /// İlk hatanın yeri; ağaç o noktaya kadardır.
    pub error: Option<usize>,
}

/// Belgeyi okur. Açıklamalar ve sondaki virgüller kabul edilir; art arda gelen kökler
/// (satır başına bir JSON) ayrı ayrı durur.
pub fn parse(t: &[u8], cancel: &Cancel) -> Tree {
    let mut p = Parser {
        t,
        i: 0,
        nodes: vec![],
    };
    let error = p.run(cancel).err();
    // Yarım kalan kapsayıcılar okunan yerde biter.
    let (end, count) = (p.i as u32, p.nodes.len() as u32);
    for n in &mut p.nodes {
        if n.next == NONE {
            (n.next, n.end) = (count, end);
        }
    }
    Tree {
        nodes: p.nodes,
        error,
    }
}

struct Parser<'a> {
    t: &'a [u8],
    i: usize,
    nodes: Vec<Node>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.t.get(self.i).copied()
    }

    /// Boşlukları ve açıklamaları atlar.
    fn blank(&mut self) {
        loop {
            while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                self.i += 1;
            }
            let rest = &self.t[self.i..];
            if rest.starts_with(b"//") {
                self.i += memchr::memchr(b'\n', rest).unwrap_or(rest.len());
            } else if rest.starts_with(b"/*") {
                let end = memchr::memmem::find(&rest[2..], b"*/");
                self.i += end.map_or(rest.len(), |n| n + 4);
            } else {
                return;
            }
        }
    }

    /// İmleç açılış tırnağındadır; kapanıştan sonrasına geçer.
    fn string(&mut self) -> Result<(), usize> {
        let start = self.i;
        self.i += 1;
        loop {
            match memchr2(b'"', b'\\', &self.t[self.i..]) {
                Some(n) if self.t[self.i + n] == b'"' => {
                    self.i += n + 1;
                    return Ok(());
                }
                Some(n) if self.i + n + 2 <= self.t.len() => self.i += n + 2,
                _ => {
                    self.i = self.t.len();
                    return Err(start);
                }
            }
        }
    }

    fn run(&mut self, cancel: &Cancel) -> Result<(), usize> {
        // Açık kapsayıcılar.
        let mut stack: Vec<u32> = vec![];
        loop {
            if self.nodes.len().is_multiple_of(4096) && cancel.is_cancelled() {
                return Ok(());
            }
            self.blank();
            let Some(b) = self.peek() else {
                return if stack.is_empty() {
                    Ok(())
                } else {
                    Err(self.t.len())
                };
            };
            let parent = stack.last().copied();
            let kind = parent.map(|p| self.nodes[p as usize].kind);
            if let (Some(p), b'}' | b']') = (parent, b) {
                if (kind == Some(Kind::Object)) != (b == b'}') {
                    return Err(self.i);
                }
                self.i += 1;
                let next = self.nodes.len() as u32;
                let n = &mut self.nodes[p as usize];
                (n.next, n.end) = (next, self.i as u32);
                stack.pop();
                self.after()?;
                continue;
            }
            let at = self.i;
            if kind == Some(Kind::Object) {
                if b != b'"' {
                    return Err(at);
                }
                self.string()?;
                self.blank();
                if self.peek() != Some(b':') {
                    return Err(self.i);
                }
                self.i += 1;
                self.blank();
            }
            let value = self.i;
            let kind = match self.peek() {
                Some(b'{') => Kind::Object,
                Some(b'[') => Kind::Array,
                Some(b'"') => Kind::String,
                Some(b) if b == b'-' || b.is_ascii_digit() => Kind::Number,
                Some(b) if b.is_ascii_alphabetic() => Kind::Word,
                _ => return Err(value),
            };
            if let Some(p) = parent {
                self.nodes[p as usize].children += 1;
            }
            let id = self.nodes.len() as u32;
            self.nodes.push(Node {
                at: at as u32,
                value: value as u32,
                end: value as u32,
                parent: parent.unwrap_or(NONE),
                next: NONE,
                children: 0,
                kind,
            });
            match kind {
                Kind::Object | Kind::Array => {
                    if stack.len() == MAX_DEPTH {
                        return Err(value);
                    }
                    self.i += 1;
                    stack.push(id);
                    continue;
                }
                Kind::String => self.string()?,
                _ => {
                    let word = |b: &u8| b.is_ascii_alphanumeric() || b"+-._".contains(b);
                    self.i += self.t[self.i..].iter().take_while(|b| word(b)).count();
                }
            }
            let n = &mut self.nodes[id as usize];
            (n.end, n.next) = (self.i as u32, id + 1);
            self.after()?;
        }
    }

    /// Değerden sonra virgül, kapanış ya da belgenin sonu gelir; kökler arasında bir şey gerekmez.
    fn after(&mut self) -> Result<(), usize> {
        self.blank();
        match self.peek() {
            Some(b',') => self.i += 1,
            None | Some(b'}' | b']') => {}
            // Virgül unutulmuşsa ağaç yine sürer: sonraki düğüm yeni satırdadır.
            Some(b'"' | b'{' | b'[') => {}
            Some(b) if b.is_ascii_alphanumeric() || b == b'-' => {}
            Some(_) => return Err(self.i),
        }
        Ok(())
    }
}

/// Dizge değerinin kaçışları çözülmüş hali.
pub fn unescape(raw: &[u8]) -> String {
    let inner = raw.strip_prefix(b"\"").unwrap_or(raw);
    let inner = inner.strip_suffix(b"\"").unwrap_or(inner);
    let text = String::from_utf8_lossy(inner);
    if !text.contains('\\') {
        return text.into_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut units: Vec<u16> = vec![];
    let mut rest = &*text;
    let flush = |units: &mut Vec<u16>, out: &mut String| {
        out.extend(char::decode_utf16(units.drain(..)).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    };
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c != '\\' {
            flush(&mut units, &mut out);
            out.push(c);
            continue;
        }
        let Some(e) = rest.chars().next() else { break };
        rest = &rest[e.len_utf8()..];
        let code = (e == 'u').then(|| rest.get(..4).and_then(|h| u16::from_str_radix(h, 16).ok()));
        if let Some(Some(code)) = code {
            // Vekil çiftin iki yarısı birlikte çözülür.
            units.push(code);
            rest = &rest[4..];
            continue;
        }
        flush(&mut units, &mut out);
        match e {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            '"' | '\\' | '/' => out.push(e),
            _ => out.extend(['\\', e]),
        }
    }
    flush(&mut units, &mut out);
    out
}

impl Tree {
    pub fn roots(&self) -> impl Iterator<Item = u32> + '_ {
        self.siblings(0, self.nodes.len() as u32)
    }
    pub fn children(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let n = &self.nodes[id as usize];
        let to = if n.is_open_kind() { n.next } else { id };
        self.siblings(id + 1, to)
    }
    fn siblings(&self, from: u32, to: u32) -> impl Iterator<Item = u32> + '_ {
        let mut at = from;
        std::iter::from_fn(move || {
            let id = (at < to).then_some(at)?;
            at = self.nodes[id as usize].next.max(id + 1);
            Some(id)
        })
    }
    /// Konumun içinde bulunduğu en derin düğüm.
    pub fn node_at(&self, pos: usize) -> Option<u32> {
        let mut id = self
            .nodes
            .partition_point(|n| n.at as usize <= pos)
            .checked_sub(1)? as u32;
        while pos > self.nodes[id as usize].end as usize {
            let up = self.nodes[id as usize].parent;
            if up == NONE {
                break;
            }
            id = up;
        }
        Some(id)
    }
    /// Kapsayanlar, yakından uzağa.
    pub fn ancestors(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let up = |id: u32| Some(self.nodes[id as usize].parent).filter(|p| *p != NONE);
        std::iter::successors(up(id), move |id| up(*id))
    }
    /// Kökten düğüme adımlar. `read` belgeden bir aralık okur.
    pub fn path(&self, id: u32, read: impl Fn(Range<usize>) -> Vec<u8>) -> Vec<Step> {
        let mut steps = vec![];
        let mut at = id;
        loop {
            let n = &self.nodes[at as usize];
            if n.has_key() {
                let raw = read(n.at as usize..n.value as usize);
                let end = memchr::memrchr(b'"', &raw).map_or(raw.len(), |e| e + 1);
                steps.push(Step::Key(unescape(&raw[..end])));
            } else if n.parent != NONE {
                let i = self.children(n.parent).position(|c| c == at);
                steps.push(Step::Index(i.unwrap_or(0) as u32));
            }
            if n.parent == NONE {
                break;
            }
            at = n.parent;
        }
        steps.reverse();
        steps
    }
}

/// Yolun JavaScript ve jq'da geçerli yazımı: `$.a.b[3]["x y"]`.
pub fn write_path(steps: &[Step]) -> String {
    let mut out = String::from("$");
    for s in steps {
        match s {
            Step::Index(i) => out.push_str(&format!("[{i}]")),
            Step::Key(k) => {
                let plain = !k.starts_with(|c: char| c.is_ascii_digit())
                    && !k.is_empty()
                    && k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$');
                if plain {
                    out.push('.');
                    out.push_str(k);
                } else {
                    out.push_str(&format!("[\"{}\"]", k.replace('\\', "\\\\").replace('"', "\\\"")));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(t: &str) -> Tree {
        parse(t.as_bytes(), &Cancel::default())
    }
    fn path(t: &str, at: &str) -> String {
        let tree = tree(t);
        let id = tree.node_at(t.find(at).unwrap()).unwrap();
        write_path(&tree.path(id, |r| t.as_bytes()[r].to_vec()))
    }

    #[test]
    fn nodes_know_their_place() {
        let t = r#"{"a": [1, {"b c": true}, []], "d": "x\"y", // not
            "e": null,}"#;
        let tree = tree(t);
        assert_eq!(tree.error, None);
        let kinds: Vec<_> = tree.nodes.iter().map(|n| n.kind).collect();
        use Kind::*;
        assert_eq!(kinds, [Object, Array, Number, Object, Word, Array, String, Word]);
        assert_eq!(tree.children(0).collect::<Vec<_>>(), [1, 6, 7]);
        assert_eq!(tree.children(1).collect::<Vec<_>>(), [2, 3, 5]);
        assert_eq!((tree.nodes[0].children, tree.nodes[1].children), (3, 3));
        assert_eq!(&t[tree.nodes[6].range()], r#""x\"y""#);
        assert_eq!(path(t, "true"), r#"$.a[1]["b c"]"#);
        assert_eq!(path(t, "null"), "$.e");
        assert_eq!(path(t, "{"), "$");
        // İki değer arasındaki boşluk kapsayana aittir.
        assert_eq!(path(t, " // not"), "$");
    }

    #[test]
    fn broken_text_keeps_the_part_before_it() {
        for (t, error, nodes) in [
            (r#"{"a": 1, b: 2}"#, Some(9), 2),
            (r#"{"a": [1, 2"#, Some(11), 4),
            (r#"["açık"#, Some(1), 2),
            ("[1}", Some(2), 2),
            ("", None, 0),
            ("[1 2]", None, 3),
        ] {
            let tree = tree(t);
            assert_eq!((tree.error, tree.nodes.len()), (error, nodes), "{t}");
            assert!(
                tree.nodes
                    .iter()
                    .all(|n| n.next as usize <= nodes && n.end as usize <= t.len())
            );
        }
        let deep = "[".repeat(100_000);
        assert_eq!(tree(&deep).error, Some(MAX_DEPTH));
    }

    #[test]
    fn lines_of_json_are_separate_roots() {
        let t = "{\"a\":1}\n{\"a\":2}\n";
        let tree = tree(t);
        assert_eq!(tree.roots().collect::<Vec<_>>(), [0, 2]);
        assert_eq!(tree.error, None);
    }

    #[test]
    fn escapes_are_resolved() {
        assert_eq!(unescape(br#""a\n\u00e7\ud83d\ude00\"""#), "a\nç😀\"");
        assert_eq!(unescape(br#""\ud83d x""#), "\u{fffd} x");
        assert_eq!(unescape(br#""\q\u12""#), "\\q\\u12");
    }
}
