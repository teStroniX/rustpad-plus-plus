//! SQL; öncelik T-SQL'de olmak üzere yaygın lehçeler.
//!
//! Ana bölümler (`FROM`, `WHERE`, `JOIN`…) yeni satıra alınır, sütunlar alt alta yazılır,
//! `BEGIN … END` ve alt sorgular girintilenir. Kullanıcının kendi satır sonları korunur;
//! anahtar sözcüklerin harf büyüklüğü yalnızca istenirse değişir.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Word,
    Quoted,
    /// `-- …`
    Line,
    /// `/* … */`
    Block,
    Op,
    Comma,
    Open,
    Close,
    Semi,
    /// `GO` gibi tek başına bir satır olması gereken komut.
    Raw,
}

struct Tok {
    kind: Kind,
    at: usize,
    end: usize,
    ws: bool,
    lines: usize,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || !c.is_ascii() || matches!(c, b'_' | b'$' | b'.')
}

fn is_op(c: u8) -> bool {
    matches!(
        c,
        b'+' | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'='
            | b'<'
            | b'>'
            | b'!'
            | b'|'
            | b'&'
            | b'^'
            | b'~'
            | b':'
            | b'?'
    )
}

fn is_comment(k: Kind) -> bool {
    matches!(k, Kind::Line | Kind::Block)
}

const AMBIGUOUS: Cause = (
    "ters bölüyle kaçırılmış tırnak desteklenmiyor",
    "backslash-escaped quotes are not supported",
);
const EXTRA: Cause = ("fazladan kapanış ayracı", "unexpected closing bracket");
const UNCLOSED: Cause = ("ayraç kapatılmamış", "unclosed bracket");

fn lex(b: &[u8]) -> Result<Vec<Tok>, Error> {
    let mut v: Vec<Tok> = vec![];
    let mut i = 0;
    loop {
        let (at, lines) = skip_ws(b, i);
        let ws = at > i;
        let Some(&c) = b.get(at) else { return Ok(v) };
        let next = b.get(at + 1).copied().unwrap_or(0);
        let (kind, end) = if let Some(end) = raw_line(b, at).filter(|_| lines > 0 || v.is_empty()) {
            (Kind::Raw, end)
        } else {
            match c {
                b'\'' | b'"' | b'`' => (Kind::Quoted, doubled_end(b, at, c)?),
                b'[' => (Kind::Quoted, bracket_end(b, at)?),
                b'-' if next == b'-' => (Kind::Line, line_end(b, at)),
                b'/' if next == b'*' => (Kind::Block, comment_end(b, at)?),
                b',' => (Kind::Comma, at + 1),
                b'(' => (Kind::Open, at + 1),
                b')' => (Kind::Close, at + 1),
                b';' => (Kind::Semi, at + 1),
                b'$' if let Some(end) = dollar_end(b, at) => (Kind::Quoted, end),
                b'@' | b'#' if is_word(next) || matches!(next, b'@' | b'#') => {
                    let lead = b[at..].iter().take_while(|c| matches!(c, b'@' | b'#')).count();
                    (Kind::Word, word_end(b, at + lead))
                }
                _ if is_word(c) => (Kind::Word, word_end(b, at)),
                _ => (Kind::Op, op_end(b, at)),
            }
        };
        v.push(Tok {
            kind,
            at,
            end,
            ws,
            lines,
        });
        i = end;
    }
}

fn word_end(b: &[u8], at: usize) -> usize {
    let more = |c: &&u8| is_word(**c) || matches!(**c, b'@' | b'#');
    at + b[at..].iter().take_while(more).count()
}

fn op_end(b: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while let Some(&c) = b.get(i) {
        let next = b.get(i + 1).copied().unwrap_or(0);
        let comment = c == b'-' && next == b'-' || c == b'/' && next == b'*';
        let lone = matches!(c, b'@' | b'#') && !is_word(next) && !matches!(next, b'@' | b'#');
        if comment || !(is_op(c) || lone) {
            break;
        }
        i += 1;
    }
    i
}

/// Tırnak ikilenerek kaçırılır.
fn doubled_end(b: &[u8], at: usize, quote: u8) -> Result<usize, Error> {
    let mut i = at + 1;
    loop {
        i = memchr::memchr(quote, b.get(i..).unwrap_or_default()).ok_or((at, UNTERMINATED))? + i + 1;
        if b.get(i) == Some(&quote) {
            i += 1;
            continue;
        }
        // MySQL'in `'it\'s'` yazımı ile Windows yolu (`'C:\'`) ancak devamından ayrılır.
        if quote == b'\'' && b[i - 2] == b'\\' && i - 2 > at && b.get(i).is_some_and(|c| is_word(*c)) {
            return Err((i - 2, AMBIGUOUS));
        }
        return Ok(i);
    }
}

fn bracket_end(b: &[u8], at: usize) -> Result<usize, Error> {
    let mut i = at + 1;
    loop {
        i = memchr::memchr(b']', b.get(i..).unwrap_or_default()).ok_or((at, UNCLOSED))? + i + 1;
        if b.get(i) != Some(&b']') {
            return Ok(i);
        }
        i += 1;
    }
}

/// İç içe olabilen yorum.
fn comment_end(b: &[u8], at: usize) -> Result<usize, Error> {
    let (mut i, mut depth) = (at + 2, 1);
    while i + 1 < b.len() {
        match &b[i..i + 2] {
            b"*/" => {
                (i, depth) = (i + 2, depth - 1);
                if depth == 0 {
                    return Ok(i);
                }
            }
            b"/*" => (i, depth) = (i + 2, depth + 1),
            _ => i += 1,
        }
    }
    Err((at, OPEN_COMMENT))
}

/// PostgreSQL'in `$ad$ … $ad$` metni.
fn dollar_end(b: &[u8], at: usize) -> Option<usize> {
    let name = b[at + 1..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count();
    let end = at + 1 + name;
    if b.get(end) != Some(&b'$') || b[at + 1].is_ascii_digit() {
        return None;
    }
    let mark = &b[at..=end];
    find(b, end + 1, mark).map(|i| i + mark.len())
}

/// Satır başındaki istemci komutunun sonu.
fn raw_line(b: &[u8], at: usize) -> Option<usize> {
    let end = line_end(b, at);
    let line = b[at..end].trim_ascii_end();
    let end = at + line.len();
    let mut words = line.split(|c| is_blank(*c)).filter(|w| !w.is_empty());
    let first = words.next()?;
    let is_go = first.eq_ignore_ascii_case(b"GO")
        && match words.next() {
            None => true,
            Some(w) => w.iter().all(u8::is_ascii_digit) && words.next().is_none() || w.starts_with(b"--"),
        };
    let client = first.eq_ignore_ascii_case(b"DELIMITER")
        || matches!(first[0], b':' | b'\\') && first.get(1).is_some_and(u8::is_ascii_alphabetic);
    (is_go || client || line == b"/").then_some(end)
}

pub(super) fn reformat(b: &[u8], style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let v = lex(b)?;
    let mut out = match style {
        Some(st) => pretty(b, &v, st)?,
        None => minify(b, &v),
    };
    let words = |b: &[u8], v: &[Tok]| -> Vec<(Kind, Vec<u8>)> {
        v.iter()
            .filter(|t| style.is_some() || !dropped(b, t))
            .map(|t| (t.kind, b[t.at..t.end].to_vec()))
            .collect()
    };
    if lex(&out).is_ok_and(|w| words(&out, &w) == words(b, &v)) {
        if let Some(st) = style {
            recase(&mut out, st.options.sql_keywords);
        }
        Ok(out)
    } else {
        Err((0, UNSAFE))
    }
}

/// Ayrılmış sözcüklerin yazımını değiştirir. Bunlar tırnaksız ad olamadığından anlam değişmez;
/// ad olabilen sözcükler (`name`, `date`, `count`) olduğu gibi kalır.
fn recase(b: &mut [u8], case: KeywordCase) {
    if case == KeywordCase::Keep {
        return;
    }
    let Ok(v) = lex(b) else { return };
    let mut member = false;
    for t in &v {
        let text = &mut b[t.at..t.end];
        // `t.order` gibi yazımlarda sözcük addır.
        let name = std::mem::replace(&mut member, text.ends_with(b"."));
        if t.kind != Kind::Word || name || !text.iter().all(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let word = String::from_utf8_lossy(text).to_ascii_uppercase();
        if RESERVED.binary_search(&word.as_str()).is_ok() {
            match case {
                KeywordCase::Lower => text.make_ascii_lowercase(),
                _ => text.make_ascii_uppercase(),
            }
        }
    }
}

/// Yaygın lehçelerde ayrılmış olan sözcükler; sıralıdır.
pub(super) const RESERVED: &[&str] = &[
    "ALL",
    "ALTER",
    "AND",
    "ANY",
    "AS",
    "ASC",
    "BEGIN",
    "BETWEEN",
    "BY",
    "CASE",
    "CHECK",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "DECLARE",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "EXCEPT",
    "EXEC",
    "EXECUTE",
    "EXISTS",
    "FETCH",
    "FOR",
    "FOREIGN",
    "FROM",
    "FULL",
    "FUNCTION",
    "GRANT",
    "GROUP",
    "HAVING",
    "IF",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTERSECT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LIKE",
    "LIMIT",
    "MERGE",
    "NOT",
    "NULL",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "OVER",
    "PRIMARY",
    "PROCEDURE",
    "REFERENCES",
    "RETURN",
    "REVOKE",
    "RIGHT",
    "SELECT",
    "SET",
    "TABLE",
    "THEN",
    "TOP",
    "TRIGGER",
    "TRUNCATE",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WHILE",
    "WITH",
];

/// Küçültmede silinen yorum; sorgu ipuçları (`/*+`, `/*!`, `--+`) kalır.
fn dropped(b: &[u8], t: &Tok) -> bool {
    is_comment(t.kind) && !matches!(b.get(t.at + 2), Some(b'+' | b'!'))
}

fn is_compare(text: &[u8]) -> bool {
    matches!(
        text,
        b"=" | b"<" | b">" | b"<>" | b"!=" | b"<=" | b">=" | b"+=" | b"-=" | b"*=" | b"/="
    )
}

fn minify(b: &[u8], v: &[Tok]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut prev: Option<&Tok> = None;
    let mut ws = false;
    for t in v {
        ws |= t.ws;
        if dropped(b, t) {
            ws = true;
            continue;
        }
        if let Some(p) = prev {
            let tight = |t: &Tok, bracket| {
                matches!(t.kind, Kind::Comma | Kind::Semi)
                    || t.kind == bracket
                    || t.kind == Kind::Op && is_compare(&b[t.at..t.end])
            };
            let ops = p.kind == Kind::Op && t.kind == Kind::Op;
            if p.kind == Kind::Raw || t.kind == Kind::Raw || p.kind == Kind::Line {
                out.push(b'\n');
            } else if ws && (ops || !(tight(p, Kind::Open) || tight(t, Kind::Close))) {
                out.push(b' ');
            }
        }
        out.extend_from_slice(&b[t.at..t.end]);
        (prev, ws) = (Some(t), false);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stmt {
    None,
    Query,
    Update,
    Merge,
    /// `CREATE`/`ALTER`/`GRANT`: içindeki eylem adları yeni deyim başlatmaz.
    Define,
    If,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Clause {
    None,
    /// Virgülden sonra satır açılan sütun listesi.
    List,
    Condition,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Query {
    stmt: Stmt,
    clause: Clause,
    /// `SELECT`/`SET` sonrası, ilk sütundan önce.
    first: bool,
    /// Listede birden çok öğe var.
    multi: bool,
    between: bool,
    /// `IF`/`WHILE`/`ELSE` sonrası tek deyim bekleniyor.
    guard: bool,
    /// O tek deyimin ek girintisi.
    extra: usize,
    /// `CREATE TABLE`/`TABLE`: sıradaki ayraç sütun listesidir.
    table: bool,
    /// `CREATE PROCEDURE … AS`: `AS` gövdeyi başlatır.
    body: bool,
}

const FRESH: Query = Query {
    stmt: Stmt::None,
    clause: Clause::None,
    first: false,
    multi: false,
    between: false,
    guard: false,
    extra: 0,
    table: false,
    body: false,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Frame {
    /// `BEGIN … END`
    Begin,
    /// `THEN`/`LOOP`/`DO … END`
    Then,
    Case,
    Sub,
    List,
    Inline,
}

struct Opened {
    frame: Frame,
    /// Açıldığı satırın girintisi.
    at: usize,
    outer: Query,
}

fn any(w: &str, list: &[&str]) -> bool {
    list.contains(&w)
}

const JOIN: &[&str] = &[
    "LEFT", "RIGHT", "FULL", "INNER", "CROSS", "OUTER", "NATURAL", "JOIN",
];
const JOIN_BEFORE: &[&str] = &[
    "LEFT", "RIGHT", "FULL", "INNER", "CROSS", "OUTER", "NATURAL", "HASH", "LOOP", "MERGE", "REMOTE",
    "LATERAL",
];
const SECTION: &[&str] = &[
    "FROM",
    "WHERE",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION",
    "EXCEPT",
    "INTERSECT",
    "VALUES",
    "RETURNING",
    "WINDOW",
    "QUALIFY",
];
/// Önünde satır sonu olmasa da deyim başlatanlar.
const STRONG: &[&str] = &[
    "DECLARE",
    "PRINT",
    "EXEC",
    "EXECUTE",
    "IF",
    "WHILE",
    "RETURN",
    "CREATE",
    "ALTER",
    "DROP",
    "TRUNCATE",
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "RAISERROR",
    "SET",
    "WITH",
    "BREAK",
    "CONTINUE",
];
/// Yalnızca satır başındaysa deyim başlatanlar.
const WEAK: &[&str] = &[
    "USE",
    "OPEN",
    "CLOSE",
    "DEALLOCATE",
    "FETCH",
    "THROW",
    "COMMIT",
    "ROLLBACK",
    "SAVE",
    "GRANT",
    "REVOKE",
    "DENY",
    "BREAK",
    "CONTINUE",
    "WAITFOR",
    "CALL",
    "GOTO",
    "REPLACE",
    "EXPLAIN",
    "SHOW",
    "BULK",
    "DBCC",
    "ANALYZE",
    "VACUUM",
    "COMMENT",
    "START",
];
/// Bunlardan sonra gelen eylem adı deyim değildir (`ON DELETE`, `FOR UPDATE`, `GRANT EXECUTE`).
const NOT_AFTER: &[&str] = &[
    "FOR", "ON", "OF", "INSTEAD", "BEFORE", "AFTER", "GRANT", "REVOKE", "DENY", "OR", "KEY", "TO", "NO",
    "NOT", "IS",
];
const NAMED: &[&str] = &[
    "TABLE",
    "VIEW",
    "PROCEDURE",
    "PROC",
    "FUNCTION",
    "TRIGGER",
    "INDEX",
    "DATABASE",
    "SCHEMA",
    "COLUMN",
    "CONSTRAINT",
    "TYPE",
    "SEQUENCE",
    "USER",
    "ROLE",
    "SYNONYM",
    "STATISTICS",
];

struct Printer<'a> {
    b: &'a [u8],
    v: &'a [Tok],
    /// Büyük harfli sözcükler; sözcük olmayanlar boş.
    up: Vec<String>,
    q: Query,
    open: Vec<Opened>,
    /// Sütunlar alt alta yazılır.
    columns: bool,
}

impl Printer<'_> {
    /// Yorumlar atlanarak sonraki/önceki sözcüğün sırası.
    fn after(&self, i: usize) -> Option<usize> {
        (i + 1..self.v.len()).find(|k| !is_comment(self.v[*k].kind))
    }
    fn before(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|k| !is_comment(self.v[*k].kind))
    }
    fn word(&self, i: Option<usize>) -> &str {
        i.map_or("", |i| &self.up[i])
    }
    fn kind(&self, i: Option<usize>) -> Option<Kind> {
        i.map(|i| self.v[i].kind)
    }
    fn top(&self) -> Option<Frame> {
        self.open.last().map(|o| o.frame)
    }
    /// İçinde deyim ve bölüm bulunabilen yer.
    fn is_query(&self) -> bool {
        matches!(self.top(), None | Some(Frame::Begin | Frame::Then | Frame::Sub))
    }
    fn level(&self) -> usize {
        self.open.last().map_or(0, |o| o.at + 1) + self.q.extra
    }
    fn push(&mut self, frame: Frame, at: usize) {
        self.open.push(Opened {
            frame,
            at,
            outer: self.q,
        });
        if frame != Frame::Case && frame != Frame::Inline {
            self.q = FRESH;
        } else {
            self.q.extra = 0;
        }
    }

    /// `i`'den sonraki listede, bölüm bitmeden virgül var mı?
    fn has_comma(&self, i: usize) -> bool {
        let mut depth = 0usize;
        for k in i + 1..self.v.len() {
            match self.v[k].kind {
                Kind::Open => depth += 1,
                Kind::Close if depth == 0 => return false,
                Kind::Close => depth -= 1,
                Kind::Comma if depth == 0 => return true,
                Kind::Semi | Kind::Raw => return false,
                Kind::Word if depth == 0 => {
                    let w = self.up[k].as_str();
                    if any(w, SECTION)
                        || any(
                            w,
                            &["SELECT", "INTO", "INSERT", "UPDATE", "DELETE", "DECLARE", "ORDER"],
                        )
                    {
                        return false;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Sözcük yeni bir deyim başlatıyor mu? `line`: satır başında.
    fn starts(&self, i: usize, line: bool) -> bool {
        let (p, n) = (self.before(i), self.after(i));
        let (w, prev, next) = (self.up[i].as_str(), self.word(p), self.word(n));
        if w == "SELECT" {
            return true;
        }
        if !(any(w, STRONG) || line && any(w, WEAK)) {
            return false;
        }
        let first =
            p.is_none() || matches!(self.kind(p), Some(Kind::Semi | Kind::Raw)) || self.q.stmt == Stmt::None;
        // İşlenen beklenen yerdeki sözcük bir addır.
        if matches!(self.kind(p), Some(Kind::Comma | Kind::Op | Kind::Open)) || self.q.first {
            return false;
        }
        if first {
            return true;
        }
        let action = !any(
            w,
            &[
                "DECLARE",
                "PRINT",
                "RAISERROR",
                "WHILE",
                "BREAK",
                "CONTINUE",
                "RETURN",
            ],
        );
        // `SET NOCOUNT ON` bitmiş bir deyimdir, `ON DELETE` ise bir koşul.
        let blocked = any(prev, NOT_AFTER) && (prev != "ON" || self.q.stmt == Stmt::Define);
        if action && blocked || prev == "AS" && !line {
            return false;
        }
        let define = self.q.stmt == Stmt::Define;
        match w {
            "WITH" => false,
            "SET" => !matches!(self.q.stmt, Stmt::Update | Stmt::Merge | Stmt::Define),
            "IF" => !any(prev, NAMED) && !(define && !line),
            "EXEC" | "EXECUTE" => prev != "WITH",
            "INSERT" | "UPDATE" | "DELETE" => {
                prev != "THEN" && self.kind(n) != Some(Kind::Open) && !(define && !line)
            }
            "MERGE" => next != "JOIN" && !any(prev, JOIN),
            "ALTER" | "DROP" | "CREATE" => !any(next, &["COLUMN", "CONSTRAINT"]) && !(define && !line),
            _ => true,
        }
    }

    /// Bölüm başlatan sözcük (`FROM`, `GROUP BY`, `JOIN`…).
    fn section(&self, i: usize) -> bool {
        let (p, n) = (self.before(i), self.after(i));
        let (w, prev, next) = (self.up[i].as_str(), self.word(p), self.word(n));
        let star = p.is_some_and(|p| self.b[self.v[p].at..self.v[p].end] == *b"*");
        if !matches!(self.q.stmt, Stmt::Query | Stmt::Update | Stmt::Merge)
            || matches!(self.kind(p), Some(Kind::Comma))
            || self.kind(p) == Some(Kind::Op) && !star
            || prev == "AS"
        {
            return false;
        }
        match w {
            "FROM" => !any(prev, &["DELETE", "DISTINCT"]),
            "GROUP" | "ORDER" => next == "BY" && prev != "WITHIN",
            "SET" => self.q.stmt == Stmt::Update,
            "INTO" => self.q.clause == Clause::List,
            "WHEN" | "USING" => self.q.stmt == Stmt::Merge,
            "ON" => self.q.stmt == Stmt::Merge && self.q.clause == Clause::Other,
            _ if any(w, JOIN) => !any(prev, JOIN_BEFORE) && self.kind(n) != Some(Kind::Open),
            _ => any(w, SECTION) && self.kind(n).is_some(),
        }
    }

    fn enter(&mut self, i: usize) {
        let w = self.up[i].as_str();
        let extra = usize::from(self.q.guard);
        let stmt = match w {
            "SELECT" | "INSERT" | "DELETE" | "WITH" => Stmt::Query,
            "UPDATE" => Stmt::Update,
            "MERGE" => Stmt::Merge,
            "CREATE" | "ALTER" | "GRANT" | "REVOKE" | "DENY" | "DROP" => Stmt::Define,
            "IF" | "WHILE" | "ELSIF" | "ELSEIF" => Stmt::If,
            _ => Stmt::Other,
        };
        // `UNION … SELECT` ve `INSERT … SELECT` aynı deyimin devamıdır.
        let extra = if w == "SELECT" && self.q.stmt == Stmt::Query {
            self.q.extra
        } else {
            extra
        };
        self.q = Query {
            stmt,
            extra,
            guard: any(w, &["IF", "WHILE"]),
            ..FRESH
        };
        if w == "SELECT" {
            self.list(i);
        }
    }

    fn list(&mut self, i: usize) {
        self.q.clause = Clause::List;
        self.q.multi = self.columns && self.has_comma(i);
        self.q.first = true;
    }
}

/// `SELECT` sonrası sütundan sayılmayan sözcükler.
fn is_modifier(prev: &str, w: &str, kind: Kind) -> bool {
    any(w, &["DISTINCT", "ALL", "TOP", "PERCENT"])
        || prev == "TOP"
        || prev == "WITH" && w == "TIES"
        || w == "WITH"
        || is_comment(kind)
}

fn pretty(b: &[u8], v: &[Tok], st: &Style) -> Result<Vec<u8>, Error> {
    let up = v
        .iter()
        .map(|t| {
            let word = matches!(t.kind, Kind::Word) && t.end - t.at <= 16;
            let text = if word { &b[t.at..t.end] } else { &[] };
            String::from_utf8_lossy(text).to_ascii_uppercase()
        })
        .collect();
    let mut p = Printer {
        b,
        v,
        up,
        q: FRESH,
        open: vec![],
        columns: st.options.sql_columns,
    };
    let mut out: Vec<u8> = Vec::with_capacity(b.len() + b.len() / 3);
    // Sıradaki sözcükten önce satır açılacak; bulunulan satırın girintisi.
    let (mut pending, mut line) = (false, 0usize);
    // `END`/`BEGIN` sonrasında aynı satırda kalabilecek sözcükler bekleniyor.
    let (mut tail, mut hard) = (false, false);
    // Kapanan blok `BEGIN` ile değil `THEN`/`LOOP` ile açılmıştı.
    let mut then_end = false;
    for i in 0..v.len() {
        let t = &v[i];
        let text = &b[t.at..t.end];
        let w = p.up[i].clone();
        let (pi, ni) = (p.before(i), p.after(i));
        let prev = p.word(pi).to_owned();
        let next = p.word(ni).to_owned();
        let user = t.lines > 0;
        let mut brk = user || hard;
        let mut blank = st.options.blank_lines && t.lines > 1;
        let mut ind = None;
        let mut glued = false;

        if is_comment(t.kind) {
            let level = p.level();
            if user || hard {
                let deep = p.is_query()
                    && p.q.stmt != Stmt::None
                    && !pending
                    && !ni.is_some_and(|n| {
                        p.starts(n, true)
                            || p.section(n)
                            || any(p.word(Some(n)), &["BEGIN", "END", "ELSE"])
                            || matches!(v[n].kind, Kind::Raw | Kind::Close)
                    });
                let list = p.q.first || p.q.clause == Clause::List && pending;
                line = level + usize::from(deep || list && p.is_query());
                st.line(&mut out, blank, line);
            } else if t.ws && !out.is_empty() {
                out.push(b' ');
            }
            out.extend_from_slice(text);
            hard = t.kind == Kind::Line;
            continue;
        }
        // `END IF`, `END LOOP`: ikinci sözcük yeni deyim değildir.
        let mut closing = false;
        if tail {
            tail = false;
            closing = then_end && !user && any(&w, &["IF", "LOOP", "WHILE", "CASE"]);
            pending = !(any(
                &w,
                &["TRY", "CATCH", "IF", "LOOP", "WHILE", "CASE", "CONVERSATION"],
            ) && !user
                || matches!(t.kind, Kind::Semi | Kind::Comma | Kind::Close));
            if any(&w, &["TRY", "CATCH"]) {
                (brk, pending) = (false, false);
            }
        }
        let started = std::mem::take(&mut pending);
        brk |= started;

        match t.kind {
            Kind::Raw => {
                (p.open, p.q) = (vec![], FRESH);
                (brk, ind, pending) = (true, Some(0), true);
            }
            Kind::Semi => {
                (brk, glued) = (hard, true);
                if p.is_query() {
                    p.q = FRESH;
                    pending = true;
                }
            }
            Kind::Comma => {
                (brk, glued) = (hard, true);
                let list = p.is_query() && p.q.clause == Clause::List && p.q.multi;
                pending = list || p.top() == Some(Frame::List);
            }
            Kind::Open => {
                if p.q.first && !is_modifier(&prev, &w, t.kind) {
                    brk |= p.q.multi;
                    p.q.first = false;
                }
            }
            Kind::Close => {
                let at = p
                    .open
                    .iter()
                    .rposition(|o| matches!(o.frame, Frame::Sub | Frame::List | Frame::Inline));
                let at = at.ok_or((t.at, EXTRA))?;
                let o = &p.open[at];
                let empty = p.kind(pi) == Some(Kind::Open);
                brk = !empty && (brk || o.frame != Frame::Inline);
                ind = Some(o.at);
                p.q = o.outer;
                if o.frame == Frame::List && p.q.stmt == Stmt::Define {
                    p.q.stmt = Stmt::Other;
                }
                p.open.truncate(at);
            }
            Kind::Word if w == "CASE" && !closing => {
                if p.is_query() && p.q.first {
                    brk = p.q.multi || hard;
                    p.q.first = false;
                }
            }
            Kind::Word if w == "END" && matches!(p.top(), Some(Frame::Begin | Frame::Then | Frame::Case)) => {
                let o = p.open.pop().unwrap_or(Opened {
                    frame: Frame::Case,
                    at: 0,
                    outer: FRESH,
                });
                ind = Some(o.at);
                if o.frame == Frame::Case {
                    p.q = o.outer;
                } else {
                    (brk, tail, p.q) = (true, true, FRESH);
                    then_end = o.frame == Frame::Then;
                }
            }
            Kind::Word if closing => {}
            Kind::Word if p.is_query() => {
                if w == "ELSE" || any(&w, &["ELSIF", "ELSEIF"]) {
                    if p.top() == Some(Frame::Then) {
                        ind = p.open.last().map(|o| o.at);
                        pending = w == "ELSE";
                        p.q = FRESH;
                        p.q.stmt = if w == "ELSE" { Stmt::None } else { Stmt::If };
                    } else {
                        p.q = FRESH;
                        p.q.guard = true;
                        ind = Some(p.level());
                    }
                    brk = true;
                } else if w == "BEGIN"
                    && !any(&next, &["TRAN", "TRANSACTION", "DISTRIBUTED", "WORK", "DIALOG"])
                    && p.kind(ni) != Some(Kind::Semi)
                {
                    p.q = FRESH;
                    ind = Some(p.level());
                    brk = true;
                } else if w == "BEGIN" || p.starts(i, brk || prev == "ELSE") {
                    // `ELSE IF` ve `WITH … SELECT` dışında deyim satır başındadır.
                    let same = prev == "ELSE" && w == "IF" && !user;
                    if same {
                        p.q.guard = false;
                    }
                    p.enter(i);
                    brk = !same && pi.is_some() && p.kind(pi) != Some(Kind::Open) || started;
                    ind = Some(p.level());
                } else if p.section(i) {
                    brk = true;
                    ind = Some(p.level());
                    p.q.between = false;
                    match w.as_str() {
                        "SET" => p.list(i),
                        "WHERE" | "HAVING" | "ON" => p.q.clause = Clause::Condition,
                        _ => p.q.clause = Clause::Other,
                    }
                } else if w == "ON" && p.q.stmt != Stmt::Define {
                    p.q.clause = Clause::Condition;
                } else if w == "BETWEEN" {
                    p.q.between = true;
                } else if w == "AND" && p.q.between {
                    p.q.between = false;
                } else if any(&w, &["AND", "OR"]) && p.q.clause == Clause::Condition {
                    brk |= st.options.sql_conditions;
                } else if p.q.first && !is_modifier(&prev, &w, t.kind) {
                    brk = p.q.multi || hard;
                    p.q.first = false;
                } else if w == "BY" && any(&prev, &["GROUP", "ORDER"])
                    || any(&w, JOIN) && any(&prev, JOIN_BEFORE)
                {
                    brk = hard;
                }
                match w.as_str() {
                    "TABLE" => p.q.table = !any(&prev, &["ALTER", "TRUNCATE", "DROP"]),
                    "PROC" | "PROCEDURE" | "FUNCTION" | "TRIGGER" | "VIEW" if p.q.stmt == Stmt::Define => {
                        p.q.body = !any(&prev, &["DROP"]);
                    }
                    "AS" if p.q.body && !any(&prev, &["EXEC", "EXECUTE"]) => {
                        p.q = FRESH;
                        pending = true;
                        ind = Some(p.level());
                    }
                    _ => {}
                }
            }
            _ if p.is_query() && p.q.first => {
                brk = p.q.multi || hard;
                p.q.first = false;
            }
            _ => {}
        }

        // Yerleştir.
        if (brk || hard) && !out.is_empty() {
            line = ind.unwrap_or_else(|| {
                let own = matches!(p.top(), Some(Frame::List | Frame::Inline | Frame::Case));
                p.level() + usize::from(!own && p.q.stmt != Stmt::None)
            });
            blank &= ind.is_some() && t.kind != Kind::Close;
            st.line(&mut out, blank, line);
        } else if let Some(k) = i.checked_sub(1) {
            let q = &v[k];
            let compare = |t: &Tok| t.kind == Kind::Op && is_compare(&p.b[t.at..t.end]);
            let ops = q.kind == Kind::Op && t.kind == Kind::Op;
            let none = glued || q.kind == Kind::Open || t.kind == Kind::Close;
            if !none && (t.ws || q.kind == Kind::Comma || started || !ops && (compare(q) || compare(t))) {
                out.push(b' ');
            }
        }
        out.extend_from_slice(text);
        hard = t.kind == Kind::Raw;

        // Açılanlar, bulundukları satırın girintisine göre içeri alınır.
        if t.kind == Kind::Open {
            let sub = any(&next, &["SELECT", "WITH"]);
            let list = p.is_query() && p.q.table && p.kind(ni) != Some(Kind::Close);
            p.q.table = false;
            let frame = match () {
                () if sub => Frame::Sub,
                () if list => Frame::List,
                () => Frame::Inline,
            };
            p.push(frame, line);
            pending = frame != Frame::Inline;
        } else if w == "CASE" && !closing {
            p.push(Frame::Case, line);
        } else if w == "BEGIN" && ind.is_some() && p.q.stmt == Stmt::None {
            p.push(Frame::Begin, line);
            (tail, then_end) = (true, false);
        } else if p.is_query()
            && (w == "THEN" && p.q.stmt == Stmt::If
                || w == "LOOP" && prev != "END"
                || w == "DO" && p.q.stmt == Stmt::If)
            && !any(&prev, JOIN)
            && next != "JOIN"
        {
            if p.top() == Some(Frame::Then) && any(&prev_head(&p, i), &["ELSIF", "ELSEIF"]) {
                p.q = FRESH;
            } else {
                p.push(Frame::Then, line);
            }
            pending = true;
        }
    }
    if p.open
        .iter()
        .any(|o| matches!(o.frame, Frame::Sub | Frame::List | Frame::Inline))
    {
        return Err((b.len(), UNCLOSED));
    }
    Ok(out)
}

/// `THEN`'in ait olduğu `IF`/`ELSIF` sözcüğü.
fn prev_head(p: &Printer, i: usize) -> String {
    let heads = &["IF", "ELSIF", "ELSEIF", "WHILE"];
    let k = (0..i).rev().find(|k| any(&p.up[*k], heads));
    p.word(k).to_owned()
}
