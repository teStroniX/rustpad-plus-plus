//! XML ve HTML.
//!
//! XML'de yalnızca öğelerin arasındaki boşluk değişir; içinde metin bulunan öğe aynen kalır.
//! HTML'de satır içi öğelerin arasındaki boşluk korunur (birden çoğu bire iner), yalnızca blok
//! öğelerin çevresine satır sonu eklenir.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Open,
    Close,
    /// `<a/>` ve HTML'deki boş öğeler.
    Empty,
    Comment,
    /// İşlem yönergesi, DOCTYPE, CDATA, şablon parçası.
    Raw,
    Word,
    /// `pre`, `script` gibi içeriğine dokunulmayan öğenin tamamı.
    Whole,
}

struct Item {
    kind: Kind,
    at: usize,
    end: usize,
    name: Range<usize>,
    ws: bool,
    lines: usize,
}

const BAD_TAG: Cause = ("etiket kapatılmamış", "unterminated tag");
const MISMATCH: Cause = (
    "kapanan etiket açılanla eşleşmiyor",
    "closing tag does not match the opening one",
);
const NOT_CLOSED: Cause = ("öğe kapatılmamış", "element is not closed");
const RAZOR: Cause = (
    "Razor/Angular kod blokları desteklenmiyor",
    "Razor/Angular code blocks are not supported",
);

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track",
    "wbr",
];
const WHOLE: &[&str] = &["pre", "script", "style", "textarea"];
/// Çevresindeki boşluğun görünüme etkisi olmayan öğeler.
const BLOCK: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "meta",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "ul",
];

fn listed(list: &[&str], name: &[u8]) -> bool {
    list.iter().any(|x| x.as_bytes().eq_ignore_ascii_case(name))
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || !c.is_ascii() || matches!(c, b':' | b'_' | b'-' | b'.')
}

/// `<` ile başlayan etiketin sonu; tırnak içindeki `>` sayılmaz.
fn tag_end(b: &[u8], at: usize) -> Result<usize, Error> {
    let mut i = at + 1;
    while let Some(&c) = b.get(i) {
        match c {
            b'>' => return Ok(i + 1),
            // HTML'de tırnak yalnızca `=` sonrasında değer açar.
            b'"' | b'\'' if b[at..i].iter().rev().find(|c| !is_ws(**c)) == Some(&b'=') => {
                i = memchr::memchr(c, &b[i + 1..]).ok_or((i, UNTERMINATED))? + i + 2;
            }
            b'<' => break,
            _ => i += 1,
        }
    }
    Err((at, BAD_TAG))
}

fn lex(b: &[u8], html: bool) -> Result<Vec<Item>, Error> {
    let mut v = vec![];
    let mut i = 0;
    loop {
        let (at, lines) = skip_ws(b, i);
        if at == b.len() {
            return Ok(v);
        }
        let rest = &b[at..];
        let until = |end: &[u8], cause| find(b, at + 2, end).map(|i| i + end.len()).ok_or((at, cause));
        let mut name = at..at;
        let (kind, end) = if rest.starts_with(b"<!--") {
            let end = find(b, at + 4, b"-->").ok_or((at, OPEN_COMMENT))? + 3;
            (Kind::Comment, end)
        } else if rest.starts_with(b"<![CDATA[") {
            (Kind::Raw, until(b"]]>", BAD_TAG)?)
        } else if rest.starts_with(b"<?") {
            (Kind::Raw, until(b"?>", BAD_TAG)?)
        } else if html && rest.starts_with(b"<%") {
            (Kind::Raw, until(b"%>", BAD_TAG)?)
        } else if html && rest.starts_with(b"{{") {
            (Kind::Raw, until(b"}}", BAD_TAG)?)
        } else if rest.starts_with(b"<!") {
            (Kind::Raw, declaration_end(b, at)?)
        } else if rest[0] == b'<' && rest.get(1).is_some_and(|c| *c == b'/' || is_name(*c)) {
            let close = rest[1] == b'/';
            let from = at + 1 + usize::from(close);
            name = from..from + b[from..].iter().take_while(|c| is_name(**c)).count();
            let end = tag_end(b, at)?;
            let word = &b[name.clone()];
            if close {
                (Kind::Close, end)
            } else if b[end - 2] == b'/' || html && listed(VOID, word) {
                (Kind::Empty, end)
            } else if html && listed(WHOLE, word) {
                (Kind::Whole, whole_end(b, end, word).ok_or((at, NOT_CLOSED))?)
            } else {
                (Kind::Open, end)
            }
        } else if rest[0] == b'<' && !html {
            return Err((at, BAD_TAG));
        } else {
            let n = rest[1..]
                .iter()
                .position(|c| is_ws(*c) || *c == b'<' || html && *c == b'{')
                .map_or(rest.len(), |n| n + 1);
            if html && is_code(&rest[..n]) {
                return Err((at, RAZOR));
            }
            (Kind::Word, at + n)
        };
        v.push(Item {
            kind,
            at,
            end,
            name,
            ws: at > i,
            lines,
        });
        i = end;
    }
}

fn is_code(word: &[u8]) -> bool {
    const WORDS: &[&str] = &[
        "@",
        "@if",
        "@for",
        "@foreach",
        "@while",
        "@switch",
        "@using",
        "@model",
        "@code",
        "@functions",
        "@section",
        "@inject",
        "@inherits",
        "@page",
        "@defer",
        "@let",
        "@try",
        "@lock",
        "@do",
    ];
    let n = word
        .iter()
        .take_while(|c| **c == b'@' || c.is_ascii_alphanumeric())
        .count();
    word[0] == b'@' && listed(WORDS, &word[..n])
}

/// `<!DOCTYPE …>`; köşeli ayraç içindeki iç tanımlar dahil.
fn declaration_end(b: &[u8], at: usize) -> Result<usize, Error> {
    let mut inner = false;
    let mut i = at;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' | b'\'' => i = memchr::memchr(c, &b[i + 1..]).ok_or((i, UNTERMINATED))? + i + 1,
            b'[' => inner = true,
            b']' => inner = false,
            b'>' if !inner => return Ok(i + 1),
            _ => {}
        }
        i += 1;
    }
    Err((at, BAD_TAG))
}

fn whole_end(b: &[u8], from: usize, name: &[u8]) -> Option<usize> {
    let mut i = from;
    loop {
        i = find(b, i, b"</")? + 2;
        if starts_with_ci(&b[i..], name) && !b.get(i + name.len()).is_some_and(|c| is_name(*c)) {
            return tag_end(b, i - 2).ok();
        }
    }
}

/// Etiketin içi: tırnak dışındaki boşluklar teke iner; satıra bölünmüş öznitelikler bölünmüş kalır.
fn tag(out: &mut Vec<u8>, b: &[u8], style: Option<&Style>, depth: usize) {
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if is_ws(c) {
            let (end, lines) = skip_ws(b, i);
            let last = b[end] == b'>';
            let slash = &b[end..] == b"/>";
            match style {
                _ if last => {}
                Some(st) if lines > 0 && !slash => st.newline(out, depth + 1),
                _ => out.push(b' '),
            }
            i = end;
        } else {
            let value = matches!(c, b'"' | b'\'') && b[..i].iter().rev().find(|c| !is_ws(**c)) == Some(&b'=');
            let n = if value {
                memchr::memchr(c, &b[i + 1..]).map_or(b.len() - i, |n| n + 2)
            } else {
                1
            };
            out.extend_from_slice(&b[i..i + n]);
            i += n;
        }
    }
}

pub(super) fn reformat(b: &[u8], html: bool, style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let v = lex(b, html)?;
    let out = if html {
        self::html(b, &v, style)
    } else {
        xml(b, &v, style)?
    };
    let same = lex(&out, html)
        .is_ok_and(|w| skeleton(&out, &w, html, style.is_none()) == skeleton(b, &v, html, style.is_none()));
    if same { Ok(out) } else { Err((0, UNSAFE)) }
}

/// Boşluk ayrıntıları dışındaki içerik. HTML'de satır içi parçaların arasında boşluk olup
/// olmadığı da içeriktir.
fn skeleton(b: &[u8], v: &[Item], html: bool, minified: bool) -> Vec<(bool, Vec<u8>)> {
    let mut list = vec![];
    let (mut ws, mut edge) = (false, true);
    let head = in_head(b, v);
    for (i, t) in v.iter().enumerate() {
        ws |= t.ws;
        if minified && dropped(b, t, html) {
            continue;
        }
        let block = head[i] || is_block(b, t);
        let mut text = vec![];
        if matches!(t.kind, Kind::Open | Kind::Close | Kind::Empty) {
            tag(&mut text, &b[t.at..t.end], None, 0);
        } else {
            text.extend_from_slice(&b[t.at..t.end]);
        }
        list.push((html && ws && !edge && !block, text));
        (ws, edge) = (false, block);
    }
    list
}

/// `head` içindeki öğelerin çevresindeki boşluk hiç görünmez.
fn in_head(b: &[u8], v: &[Item]) -> Vec<bool> {
    let mut head = false;
    v.iter()
        .map(|t| {
            if listed(&["head", "body"], &b[t.name.clone()]) {
                head =
                    t.kind == Kind::Open && t.name.len() == 4 && starts_with_ci(&b[t.name.start..], b"head");
            }
            head && t.kind != Kind::Word
        })
        .collect()
}

fn is_block(b: &[u8], t: &Item) -> bool {
    listed(BLOCK, &b[t.name.clone()]) || t.kind == Kind::Raw && starts_with_ci(&b[t.at..], b"<!doctype")
}

/// Küçültmede silinen yorum. Koşullu, önemli ve sunucu/Knockout yorumları kalır.
fn dropped(b: &[u8], t: &Item, html: bool) -> bool {
    let body = &b[t.at..t.end];
    let kept = html && {
        let inner = body.get(4..).unwrap_or_default();
        let word = &inner[skip_ws(inner, 0).0..];
        matches!(inner.first(), Some(b'[' | b'!' | b'#' | b'<'))
            || word.starts_with(b"ko ")
            || word.starts_with(b"/ko")
    };
    t.kind == Kind::Comment && !kept
}

fn xml(b: &[u8], v: &[Item], style: Option<&Style>) -> Result<Vec<u8>, Error> {
    // Her öğenin kapanışı ve içeriğinin aynen kalıp kalmayacağı.
    let mut close = vec![0; v.len()];
    let mut keep = vec![false; v.len()];
    let mut open: Vec<usize> = vec![];
    for (i, t) in v.iter().enumerate() {
        match t.kind {
            Kind::Open => {
                open.push(i);
                let head = &b[t.at..t.end];
                keep[i] = find(head, 0, b"xml:space").is_some()
                    || v.get(i + 1).is_some_and(|n| n.kind == Kind::Close);
            }
            Kind::Close => {
                let o = open.pop().ok_or((t.at, MISMATCH))?;
                if b[v[o].name.clone()] != b[t.name.clone()] {
                    return Err((t.at, MISMATCH));
                }
                close[o] = i;
            }
            Kind::Word => keep[*open.last().ok_or((t.at, OUTSIDE))?] = true,
            Kind::Raw if b[t.at..].starts_with(b"<![CDATA[") => {
                keep[*open.last().ok_or((t.at, OUTSIDE))?] = true;
            }
            _ => {}
        }
    }
    if let Some(&o) = open.last() {
        return Err((v[o].at, NOT_CLOSED));
    }
    let mut out = Vec::with_capacity(b.len() + b.len() / 4);
    let (mut depth, mut i) = (0usize, 0);
    let mut opened = false;
    while let Some(t) = v.get(i) {
        i += 1;
        if style.is_none() && dropped(b, t, false) {
            continue;
        }
        depth -= usize::from(t.kind == Kind::Close);
        if let Some(st) = style {
            if t.kind == Kind::Comment && t.lines == 0 && !out.is_empty() {
                // Satır sonundaki açıklama satırında kalır.
                out.extend(t.ws.then_some(b' '));
            } else {
                st.line(
                    &mut out,
                    st.options.blank_lines && t.lines > 1 && !opened && t.kind != Kind::Close,
                    depth,
                );
            }
        }
        opened = t.kind == Kind::Open;
        match t.kind {
            Kind::Comment | Kind::Raw => out.extend_from_slice(&b[t.at..t.end]),
            _ => tag(&mut out, &b[t.at..t.end], style, depth),
        }
        if t.kind == Kind::Open {
            if keep[i - 1] {
                let end = &v[close[i - 1]];
                out.extend_from_slice(&b[t.end..end.at]);
                tag(&mut out, &b[end.at..end.end], style, depth);
                i = close[i - 1] + 1;
                opened = false;
            } else {
                depth += 1;
            }
        }
    }
    Ok(out)
}

const OUTSIDE: Cause = ("öğe dışında metin var", "text outside of an element");

/// `name` açılınca kendiliğinden kapanan öğe mi?
fn implied(top: &[u8], name: &[u8]) -> bool {
    let is = |list: &[&str], x| listed(list, x);
    match () {
        () if is(&["li"], name) => is(&["li", "p"], top),
        () if is(&["dt", "dd"], name) => is(&["dt", "dd", "p"], top),
        () if is(&["option", "optgroup"], name) => is(&["option"], top),
        () if is(&["td", "th"], name) => is(&["td", "th", "p"], top),
        () if is(&["tr"], name) => is(&["td", "th", "tr", "p", "colgroup"], top),
        () if is(&["tbody", "thead", "tfoot"], name) => {
            is(&["td", "th", "tr", "tbody", "thead", "tfoot", "colgroup"], top)
        }
        () if is(&["body"], name) => is(&["head"], top),
        () => is(&["p"], top) && listed(BLOCK, name) && !is(&["link", "meta", "option"], name),
    }
}

fn html(b: &[u8], v: &[Item], style: Option<&Style>) -> Vec<u8> {
    // Blokların derinliği ve tek satırda kalabilenler.
    let mut depth = vec![0usize; v.len()];
    let mut close = vec![None; v.len()];
    let mut open: Vec<usize> = vec![];
    let level = |open: &[usize]| {
        open.iter()
            .filter(|i| !v[**i].name.is_empty() && !listed(&["html"], &b[v[**i].name.clone()]))
            .count()
    };
    let head = in_head(b, v);
    for (i, t) in v.iter().enumerate() {
        let name = &b[t.name.clone()];
        let block = is_block(b, t);
        if block && t.kind == Kind::Close {
            if let Some(k) = open
                .iter()
                .rposition(|o| b[v[*o].name.clone()].eq_ignore_ascii_case(name))
            {
                close[open[k]] = Some(i);
                open.truncate(k);
            }
        } else if block {
            while open.last().is_some_and(|o| implied(&b[v[*o].name.clone()], name)) {
                open.pop();
            }
        }
        depth[i] = level(&open);
        if block && t.kind == Kind::Open {
            open.push(i);
        }
    }
    let one_line = |i: usize| {
        close[i].filter(|&end| {
            v[i + 1..=end].iter().all(|t| t.lines == 0) && !v[i + 1..end].iter().any(|t| is_block(b, t))
        })
    };
    let mut out = Vec::with_capacity(b.len() + b.len() / 4);
    // Bu sıraya kadar satır sonu eklenmez.
    let mut inline_until = 0;
    let (mut ws, mut edge, mut opened) = (false, true, true);
    for (i, t) in v.iter().enumerate() {
        ws |= t.ws;
        if style.is_none() && dropped(b, t, true) {
            continue;
        }
        let block = is_block(b, t) || head[i];
        let free = edge || block;
        match style {
            None if free => {}
            None => out.extend(ws.then_some(b' ')),
            Some(_) if i <= inline_until && i > 0 => out.extend((ws && !free).then_some(b' ')),
            Some(st) if free || t.lines > 0 => {
                st.line(
                    &mut out,
                    st.options.blank_lines && t.lines > 1 && !opened && t.kind != Kind::Close,
                    depth[i],
                );
            }
            Some(_) => out.extend(ws.then_some(b' ')),
        }
        match t.kind {
            Kind::Open | Kind::Close | Kind::Empty => tag(&mut out, &b[t.at..t.end], style, depth[i]),
            _ => out.extend_from_slice(&b[t.at..t.end]),
        }
        if block
            && t.kind == Kind::Open
            && let Some(end) = one_line(i)
        {
            inline_until = end;
        }
        (ws, edge, opened) = (false, block, block && t.kind == Kind::Open);
    }
    out
}
