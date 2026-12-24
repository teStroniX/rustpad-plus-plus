//! Belgenin ana hattı: işlev, tür ve bölüm bildirimleri.
use crate::Language;
use crate::highlighter::read_line;
use crate::parse::{Parser, State};
use rp_text::Snapshot;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use syntect::parsing::{Scope, ScopeStack, ScopeStackOp};

/// Bozuk dil tanımında kapsam yığınının büyümesini önler.
const MAX_DEPTH: usize = 1024;
/// Üretilmiş dosyalarda listenin sınırı.
const MAX_SYMBOLS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Type,
    Module,
    /// Başlık ya da ayar bölümü.
    Section,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
    /// Adın belgedeki yeri.
    pub range: Range<usize>,
    pub depth: usize,
}

/// İlk eşleşen önek geçerlidir.
const RULES: &[(&str, Option<SymbolKind>)] = &[
    ("entity.name.function", Some(SymbolKind::Function)),
    ("entity.name.macro", Some(SymbolKind::Function)),
    ("entity.name.namespace", Some(SymbolKind::Module)),
    ("entity.name.module", Some(SymbolKind::Module)),
    ("entity.name.package", Some(SymbolKind::Module)),
    ("entity.name.section", Some(SymbolKind::Section)),
    ("entity.section", Some(SymbolKind::Section)),
    ("entity.name.table", Some(SymbolKind::Section)),
    ("entity.name.type.module", Some(SymbolKind::Module)),
    ("entity.name.type.namespace", Some(SymbolKind::Module)),
    ("entity.name.type.class", Some(SymbolKind::Type)),
    ("entity.name.type.interface", Some(SymbolKind::Type)),
    ("entity.name.type.enum", Some(SymbolKind::Type)),
    ("entity.name.type.struct", Some(SymbolKind::Type)),
    ("entity.name.type.alias", Some(SymbolKind::Type)),
    ("entity.name.type.go", Some(SymbolKind::Type)),
    // Bazı dil tanımlarında türün geçtiği her yer böyle adlandırılır.
    ("entity.name.type", None),
    ("entity.name.class", Some(SymbolKind::Type)),
    ("entity.name.struct", Some(SymbolKind::Type)),
    ("entity.name.enum", Some(SymbolKind::Type)),
    ("entity.name.union", Some(SymbolKind::Type)),
    ("entity.name.trait", Some(SymbolKind::Type)),
    ("entity.name.interface", Some(SymbolKind::Type)),
    ("entity.name.protocol", Some(SymbolKind::Type)),
    ("entity.name.impl", Some(SymbolKind::Type)),
];

fn classify(scope: Scope) -> Option<SymbolKind> {
    let scope = scope.build_string();
    let rule = RULES.iter().find(|(p, _)| {
        let rest = scope.strip_prefix(p);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('.'))
    });
    rule.and_then(|r| r.1)
}

/// Bildirim değil kullanım olan yerler.
fn is_use(stack: &ScopeStack) -> bool {
    stack.scopes.iter().any(|s| {
        let s = s.build_string();
        [
            "meta.function-call",
            "meta.import",
            "meta.type.annotation",
            "comment",
        ]
        .iter()
        .any(|p| s.starts_with(p))
    })
}

/// Dil tanımı bildirimleri ayırt etmiyorsa satırın kendisinden bulunur.
#[derive(Clone, Copy, PartialEq)]
enum ByLine {
    No,
    /// `CREATE … ad`; dil tanımı her çağrıyı ad sayar.
    Sql,
    Swift,
    /// Türler satırdan; işlevler dil tanımından, çağrılar elenerek.
    Dart,
    /// `{` ile biten seçiciler.
    Style,
}

impl ByLine {
    fn of(l: Language) -> Self {
        match l.name {
            "Swift" => Self::Swift,
            "Dart" => Self::Dart,
            "CSS" | "SCSS" | "Less" => Self::Style,
            n if n.starts_with("SQL") => Self::Sql,
            _ => Self::No,
        }
    }

    fn find(self, line: &str) -> Option<(Range<usize>, SymbolKind)> {
        const MODIFIERS: &[&str] = &[
            "public",
            "private",
            "fileprivate",
            "internal",
            "open",
            "final",
            "static",
            "override",
            "mutating",
            "abstract",
            "sealed",
            "base",
            "indirect",
            "async",
            "class",
        ];
        const SQL_FILLER: &[&str] = &[
            "or",
            "replace",
            "alter",
            "unique",
            "clustered",
            "nonclustered",
            "global",
            "temporary",
            "temp",
            "materialized",
        ];
        let words: Vec<(usize, &str)> = {
            let split = line.split(|c: char| c.is_whitespace());
            let at = |w: &str| w.as_ptr() as usize - line.as_ptr() as usize;
            split.filter(|w| !w.is_empty()).map(|w| (at(w), w)).collect()
        };
        let name = |i: usize, stop: &[char]| {
            let (at, w) = *words.get(i)?;
            let n = w.find(stop).unwrap_or(w.len());
            (n > 0).then_some(at..at + n)
        };
        match self {
            Self::No => None,
            Self::Style => {
                let open = line.find('{')?;
                let from = line.len() - line.trim_start().len();
                let to = line[..open].trim_end().len();
                (from < to).then_some((from..to, SymbolKind::Section))
            }
            Self::Sql => {
                let is = |i: usize, w: &str| words.get(i).is_some_and(|x| x.1.eq_ignore_ascii_case(w));
                if !is(0, "create") {
                    return None;
                }
                let mut i = 1;
                while SQL_FILLER.iter().any(|w| is(i, w)) {
                    i += 1;
                }
                let routine = ["procedure", "proc", "function", "trigger"]
                    .iter()
                    .any(|w| is(i, w));
                let other = ["table", "view", "index", "type", "sequence", "schema", "database"];
                if !routine && !other.iter().any(|w| is(i, w)) {
                    return None;
                }
                i += 1;
                if is(i, "if") {
                    i += 3;
                }
                let kind = if routine {
                    SymbolKind::Function
                } else {
                    SymbolKind::Type
                };
                Some((name(i, &['(', ';', ','])?, kind))
            }
            Self::Swift | Self::Dart => {
                let types: &[&str] = if self == Self::Swift {
                    &["class", "struct", "enum", "protocol", "extension", "actor"]
                } else {
                    &["class", "enum", "mixin", "extension"]
                };
                let i = words.iter().position(|w| types.contains(&w.1) || w.1 == "func")?;
                // `class func` tür değil, işlevdir.
                let i = i + usize::from(words.get(i + 1).is_some_and(|w| w.1 == "func"));
                let plain = |w: &(usize, &str)| MODIFIERS.contains(&w.1) || w.1.starts_with('@');
                if !words[..i].iter().all(plain) || (self == Self::Dart && words[i].1 == "func") {
                    return None;
                }
                let kind = if words[i].1 == "func" {
                    SymbolKind::Function
                } else {
                    SymbolKind::Type
                };
                Some((name(i + 1, &['(', ':', '<', '{', ',', '='])?, kind))
            }
        }
    }
}

/// `line` içinde `at`te başlayan parametre listesinden sonra gövde geliyor mu?
fn has_body(line: &[u8], at: usize) -> bool {
    let mut depth = 0;
    for (i, b) in line.iter().enumerate().skip(at) {
        match b {
            b'(' => depth += 1,
            b')' if depth == 1 => {
                let rest = line[i + 1..].trim_ascii();
                return [&b"{"[..], b"=>", b"async"].iter().any(|p| rest.starts_with(p));
            }
            b')' => depth -= 1,
            _ => {}
        }
    }
    false
}

/// Belgedeki bildirimler, sırayla. `stop` doğru dönerse ya da dilin tanımı yoksa `None`.
pub fn outline(language: Language, s: &Snapshot, stop: &dyn Fn() -> bool) -> Option<Vec<Symbol>> {
    let mut parser = Parser::new(language)?;
    let by_line = ByLine::of(language);
    let mut state = parser.initial.clone();
    let mut stack = ScopeStack::new();
    let mut kinds: HashMap<Scope, Option<SymbolKind>> = HashMap::new();
    let mut out: Vec<Symbol> = vec![];
    // Üst bildirimlerin girintileri.
    let mut parents: Vec<usize> = vec![];
    let mut buf = vec![];
    let (mut line, mut pos) = (0, 0);
    while out.len() < MAX_SYMBOLS {
        if stop() {
            return None;
        }
        let info = read_line(s, line, pos, &mut buf)?;
        if let Some((parse, ops)) = parser.ops(&state, &buf, None)? {
            state = Arc::new(State::bare(parse));
            // Açık bildirim adı: yığındaki yeri, türü ve başlangıcı.
            let mut open: Option<(usize, SymbolKind, usize)> = None;
            let mut found: Vec<(Range<usize>, SymbolKind)> = vec![];
            let quoted = |s: &Scope| {
                let s = s.build_string();
                s.starts_with("comment") || s.starts_with("string")
            };
            let by_line_found = std::str::from_utf8(&buf)
                .ok()
                .filter(|_| by_line != ByLine::No && !stack.scopes.iter().any(quoted))
                .and_then(|l| by_line.find(l));
            for (at, op) in &ops {
                let at = (*at).min(buf.len());
                if let ScopeStackOp::Push(scope) = op {
                    if stack.len() >= MAX_DEPTH {
                        continue;
                    }
                    let kind = *kinds.entry(*scope).or_insert_with(|| classify(*scope));
                    if let Some(kind) = kind.filter(|_| open.is_none() && !is_use(&stack)) {
                        open = Some((stack.len(), kind, at));
                    }
                }
                if stack.apply(op).is_err() {
                    stack = ScopeStack::new();
                }
                if let Some((depth, kind, from)) = open
                    && stack.len() <= depth
                {
                    found.push((from..at, kind));
                    open = None;
                }
            }
            if let Some((_, kind, from)) = open {
                found.push((from..buf.len(), kind));
            }
            match by_line {
                ByLine::No => {}
                ByLine::Dart => found.retain(|f| f.1 == SymbolKind::Function && has_body(&buf, f.0.end)),
                _ => found.clear(),
            }
            found.extend(by_line_found);
            let indent = indent(&buf);
            for (r, kind) in found {
                let text = String::from_utf8_lossy(&buf[r.clone()]).trim().to_owned();
                if text.is_empty() {
                    continue;
                }
                let range = pos + r.start..pos + r.end;
                // `A::b` gibi parça parça işaretlenen ad tektir.
                if let Some(last) = out.last_mut()
                    && last.line == line
                    && last.kind == kind
                    && let Some(gap) = last.range.end.checked_sub(pos).and_then(|e| buf.get(e..r.start))
                    && [&b""[..], b".", b"::"].contains(&gap)
                {
                    last.name.push_str(&String::from_utf8_lossy(gap));
                    last.name.push_str(&text);
                    last.range.end = range.end;
                    continue;
                }
                while parents.last().is_some_and(|p| *p >= indent) {
                    parents.pop();
                }
                out.push(Symbol {
                    name: text,
                    kind,
                    line,
                    range,
                    depth: parents.len(),
                });
                parents.push(indent);
            }
        }
        if !info.has_next {
            break;
        }
        (line, pos) = (line + 1, pos + info.len);
    }
    Some(out)
}

fn indent(line: &[u8]) -> usize {
    let mut n = 0;
    for b in line {
        match b {
            b' ' => n += 1,
            b'\t' => n = n / 4 * 4 + 4,
            _ => break,
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    fn names(language: &str, text: &str) -> Vec<String> {
        let l = crate::languages().iter().find(|l| l.name == language);
        let l = *l.unwrap_or_else(|| panic!("{language}"));
        let s = Buffer::from_bytes(text.into()).snapshot();
        let all = outline(l, &s, &|| false).unwrap();
        for x in &all {
            assert_eq!(s.line_of(x.range.start), x.line);
        }
        let row = |x: &Symbol| format!("{}{}", "-".repeat(x.depth), x.name);
        all.iter().map(row).collect()
    }

    #[test]
    fn declarations_are_found_and_nested() {
        let check = |l: &str, text: &str, want: &[&str]| assert_eq!(names(l, text), want, "{l}");
        check(
            "Rust",
            "mod m {\n    impl T for A {\n        fn f(&self) { g(); }\n    }\n}\nenum E {}\nmacro_rules! mm { () => {} }\n",
            &["m", "-A", "--f", "E", "mm"],
        );
        check(
            "Python",
            "@dec\nclass A(B):\n    def f(self):\n        def g(): pass\n        h()\nasync def k(): pass\n",
            &["A", "-f", "--g", "k"],
        );
        check(
            "TypeScript",
            "interface I { a: B }\ntype T = X;\nexport class A<T> implements I {\n  private m(x: Foo): Bar { q(); }\n}\nconst g = (x: number) => 1;\n",
            &["I", "T", "A", "-m", "g"],
        );
        check(
            "C#",
            "using System;\nnamespace N.M\n{\n    public class A : B\n    {\n        public List<int> F(string s) { G(); return null; }\n    }\n}\n",
            &["N.M", "-A", "--F"],
        );
        check(
            "Go",
            "package main\ntype S struct { a T }\nfunc (s *S) M() { f(T{}) }\n",
            &["S", "M"],
        );
        check(
            "C",
            "struct S { int a; };\nstatic int f(int a) { g(); }\n",
            &["S", "f"],
        );
        check("TOML", "a = 1\n[x.y]\nb = 2\n[[z]]\n", &["x.y", "z"]);
        check("INI", "[bir]\na=1\n", &["bir"]);
        check("JSON", "{\"a\": 1}", &[]);
    }

    #[test]
    fn weak_grammars_are_helped_by_the_line() {
        let check = |l: &str, text: &str, want: &[&str]| assert_eq!(names(l, text), want, "{l}");
        check(
            "SQL",
            "CREATE TABLE [dbo].[Sipariş] (id int);\n-- create table yok\nselect f(1)\nCreate or Alter  PROC p @a int AS\ncreate unique index ix on t(a)\nCREATE TABLE IF NOT EXISTS k(x int)\n",
            &["[dbo].[Sipariş]", "p", "ix", "k"],
        );
        check(
            "Swift",
            "public final class A: B {\n  func f(a: Int) { g() }\n  let x = 1\n}\n/*\nstruct No {}\n*/\nextension Q {}\n",
            &["A", "-f", "Q"],
        );
        check(
            "Dart",
            "abstract class A extends C {\n  void f(int a) {\n    g();\n  }\n}\nint h(int x) => 1;\n",
            &["A", "-f", "h"],
        );
        check(
            "CSS",
            ".a, p > b {\n  color: red;\n}\n@media print {\n  #b { x: y }\n}\n",
            &[".a, p > b", "@media print", "-#b"],
        );
    }
}
