//! JavaScript ve TypeScript.
//!
//! Tam bir ayrıştırıcı yoktur: kullanıcının satır sonları korunur, girinti ayraçlardan hesaplanır,
//! kod bloklarının içi ve `;` sonrası yeni satıra alınır. Satır sonunun anlam taşıdığı
//! (noktalı virgülsüz) yazım bozulmaz.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Word,
    /// Metin ve şablon.
    Text,
    Regex,
    Line,
    Block,
    Punct,
}

struct Tok {
    kind: Kind,
    at: usize,
    end: usize,
    ws: bool,
    lines: usize,
    /// `{` veya `}`: nesne değil kod bloğu.
    block: bool,
}

const JSX: Cause = ("JSX desteklenmiyor", "JSX is not supported");
const PAIR: Cause = (
    "kapanan ayraç açılanla eşleşmiyor",
    "closing bracket does not match the opening one",
);
const UNCLOSED: Cause = ("ayraç kapatılmamış", "unclosed bracket");

const PUNCT: &[&[u8]] = &[
    b">>>=", b"...", b"===", b"!==", b"**=", b"<<=", b">>=", b">>>", b"&&=", b"||=", b"??=", b"=>", b"==",
    b"!=", b"<=", b">=", b"&&", b"||", b"??", b"?.", b"++", b"--", b"+=", b"-=", b"*=", b"/=", b"%=", b"&=",
    b"|=", b"^=", b"<<", b">>", b"**",
];
/// Kendisinden sonra ifade başlayan sözcükler.
const BEFORE_VALUE: &[&[u8]] = &[
    b"return",
    b"typeof",
    b"instanceof",
    b"in",
    b"of",
    b"new",
    b"delete",
    b"void",
    b"throw",
    b"case",
    b"do",
    b"else",
    b"await",
    b"yield",
    b"extends",
    b"default",
    b"export",
    b"import",
    b"const",
    b"let",
    b"var",
    b"as",
    b"satisfies",
];
/// Gövdesi kod bloğu olan bildirimler.
const DECLARES: &[&[u8]] = &[
    b"class",
    b"interface",
    b"enum",
    b"namespace",
    b"module",
    b"abstract",
    b"declare",
    b"function",
    b"async",
    b"export",
];

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || !c.is_ascii() || matches!(c, b'_' | b'$' | b'#' | b'\\')
}

fn is_comment(k: Kind) -> bool {
    matches!(k, Kind::Line | Kind::Block)
}

/// `${…}` içindekilerle birlikte şablonun sonu.
fn template_end(b: &[u8], start: usize) -> Result<usize, Error> {
    // Yığın: `true` şablon metni, `false` içindeki kod.
    let mut stack = vec![true];
    let mut i = start + 1;
    while let Some(&c) = b.get(i) {
        if stack.last() == Some(&true) {
            match c {
                b'\\' => i += 1,
                b'$' if b.get(i + 1) == Some(&b'{') => {
                    stack.push(false);
                    i += 1;
                }
                b'`' => {
                    stack.pop();
                    if stack.is_empty() {
                        return Ok(i + 1);
                    }
                }
                _ => {}
            }
        } else {
            match c {
                b'`' => stack.push(true),
                b'{' => stack.push(false),
                b'}' => {
                    stack.pop();
                }
                b'"' | b'\'' => i = quoted_end(b, i)? - 1,
                b'/' if b.get(i + 1) == Some(&b'*') => {
                    i = find(b, i + 2, b"*/").ok_or((i, OPEN_COMMENT))? + 1
                }
                b'/' if b.get(i + 1) == Some(&b'/') => i = line_end(b, i),
                _ => {}
            }
        }
        i += 1;
    }
    Err((start, UNTERMINATED))
}

fn regex_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let (mut i, mut class) = (start + 1, false);
    while let Some(&c) = b.get(i) {
        match c {
            b'\\' => i += 1,
            b'\n' => break,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                return Ok(i
                    + 1
                    + b[i + 1..]
                        .iter()
                        .take_while(|c| c.is_ascii_alphanumeric())
                        .count());
            }
            _ => {}
        }
        i += 1;
    }
    Err((
        start,
        ("düzenli ifade kapatılmamış", "unterminated regular expression"),
    ))
}

struct Bracket {
    byte: u8,
    block: bool,
    /// `if (…)` gibi; kapanışından sonra ifade başlar.
    control: bool,
    /// Dıştaki deyimin ilk sözcüğü.
    head: Option<Range<usize>>,
}

fn lex(b: &[u8], jsx: bool) -> Result<Vec<Tok>, Error> {
    let mut v: Vec<Tok> = vec![];
    let mut open: Vec<Bracket> = vec![];
    let mut head: Option<Range<usize>> = None;
    // Son anlamlı sözcük ve ardından ifade gelip gelemeyeceği.
    let (mut last, mut value) = (0..0, true);
    let mut i = 0;
    loop {
        let (at, lines) = skip_ws(b, i);
        let ws = at > i;
        let Some(&c) = b.get(at) else {
            return if open.is_empty() {
                Ok(v)
            } else {
                Err((b.len(), UNCLOSED))
            };
        };
        let rest = &b[at..];
        let next = rest.get(1).copied().unwrap_or(0);
        let mut block = false;
        let mut after = false;
        let (kind, end) = match c {
            b'/' if next == b'/' => (Kind::Line, line_end(b, at)),
            b'#' if next == b'!' && at == 0 => (Kind::Line, line_end(b, at)),
            b'/' if next == b'*' => (Kind::Block, find(b, at + 2, b"*/").ok_or((at, OPEN_COMMENT))? + 2),
            b'"' | b'\'' => (Kind::Text, quoted_end(b, at)?),
            b'`' => (Kind::Text, template_end(b, at)?),
            b'/' if value => (Kind::Regex, regex_end(b, at)?),
            b'<' if value && jsx && (next == b'>' || next.is_ascii_alphabetic()) => return Err((at, JSX)),
            _ if is_word(c) || c == b'.' && next.is_ascii_digit() => {
                let number = c.is_ascii_digit() || c == b'.';
                let more = |c: &&u8| is_word(**c) || number && **c == b'.';
                let mut end = at + rest.iter().take_while(more).count();
                // `1e+5` tek sayıdır; `0xe+5` ise toplama.
                let exponent = number && !matches!(next, b'x' | b'X') && matches!(b[end - 1], b'e' | b'E');
                if exponent
                    && matches!(b.get(end), Some(b'+' | b'-'))
                    && b.get(end + 1).is_some_and(u8::is_ascii_digit)
                {
                    end += 1 + b[end + 1..].iter().take_while(more).count();
                }
                // `obj.return` bir addır.
                after = BEFORE_VALUE.contains(&&b[at..end]) && !b[last.clone()].ends_with(b".");
                (Kind::Word, end)
            }
            _ => {
                // `Array<T>=>` içindeki `>` ayrı işarettir.
                let arrow = rest.starts_with(b">=>");
                let long = PUNCT.iter().filter(|_| !arrow).find(|p| {
                    rest.starts_with(p) && !(**p == b"?." && rest.get(2).is_some_and(u8::is_ascii_digit))
                });
                let end = at + long.map_or(1, |p| p.len());
                after = !matches!(&b[at..end], b"++" | b"--");
                (Kind::Punct, end)
            }
        };
        if kind == Kind::Punct && end == at + 1 {
            let prev = &b[last.clone()];
            match c {
                b'(' | b'[' => {
                    let control = c == b'(' && [&b"if"[..], b"while", b"for", b"with"].contains(&prev);
                    open.push(Bracket {
                        byte: c,
                        block: false,
                        control,
                        head: head.take(),
                    });
                }
                b'{' => {
                    let first = head.clone().map_or(&b""[..], |r| &b[r]);
                    let named = prev
                        .last()
                        .is_some_and(|c| is_word(*c) || matches!(c, b'>' | b']'))
                        && !BEFORE_VALUE.contains(&prev)
                        && prev != b"=>";
                    let in_block = open.last().is_none_or(|o| o.block);
                    block = matches!(
                        prev,
                        b"" | b")"
                            | b"=>"
                            | b";"
                            | b"{"
                            | b"}"
                            | b"else"
                            | b"do"
                            | b"try"
                            | b"finally"
                            | b"static"
                    ) || prev == b"catch"
                        || named && in_block && DECLARES.contains(&first)
                        || prev == b":" && (first == b"case" || first == b"default");
                    open.push(Bracket {
                        byte: c,
                        block,
                        control: false,
                        head: head.take(),
                    });
                }
                b')' | b']' | b'}' => {
                    let o = open.pop().ok_or((at, PAIR))?;
                    if !matches!((o.byte, c), (b'(', b')') | (b'[', b']') | (b'{', b'}')) {
                        return Err((at, PAIR));
                    }
                    block = o.block;
                    after = o.block || o.control;
                    head = if o.block { None } else { o.head };
                }
                b';' => head = None,
                _ => {}
            }
        }
        if !is_comment(kind) {
            if kind == Kind::Word && (head.is_none() || lines > 0 && open.last().is_none_or(|o| o.block)) {
                head = Some(at..end);
            }
            (last, value) = (at..end, after);
        }
        v.push(Tok {
            kind,
            at,
            end,
            ws,
            lines,
            block,
        });
        i = end;
    }
}

pub(super) fn reformat(b: &[u8], jsx: bool, style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let v = lex(b, jsx)?;
    let out = match style {
        Some(st) => pretty(b, &v, st),
        None => minify(b, &v),
    };
    let words = |b: &[u8], v: &[Tok]| -> Vec<(Kind, Vec<u8>)> {
        v.iter()
            .filter(|t| style.is_some() || !dropped(b, t))
            .map(|t| {
                let text = &b[t.at..t.end];
                // Yorum satırlarının girintisi değişebilir.
                let text = if t.kind == Kind::Block {
                    text.iter().copied().filter(|c| !is_ws(*c)).collect()
                } else {
                    text.to_vec()
                };
                (t.kind, text)
            })
            .collect()
    };
    if lex(&out, jsx).is_ok_and(|w| words(&out, &w) == words(b, &v)) {
        Ok(out)
    } else {
        Err((0, UNSAFE))
    }
}

/// Küçültmede silinen yorum; `/*!` ve `#!` kalır.
fn dropped(b: &[u8], t: &Tok) -> bool {
    is_comment(t.kind) && !b[t.at..].starts_with(b"/*!") && b[t.at] != b'#'
}

/// İki yanına boşluk konan işleçler.
fn is_spaced(p: &[u8]) -> bool {
    matches!(
        p,
        b"=" | b"=="
            | b"==="
            | b"!="
            | b"!=="
            | b"=>"
            | b"+="
            | b"-="
            | b"*="
            | b"/="
            | b"%="
            | b"**="
            | b"&&="
            | b"||="
            | b"??="
            | b"|="
            | b"&="
            | b"^="
            | b"<<="
            | b">>="
            | b">>>="
            | b"&&"
            | b"||"
            | b"??"
    )
}

/// Satırın başında veya sonunda durunca ifadenin sürdüğünü gösterenler.
fn is_joint(p: &[u8]) -> bool {
    is_spaced(p)
        || matches!(
            p,
            b"." | b"?." | b"?" | b"+" | b"-" | b"/" | b"%" | b"|" | b"&" | b"^" | b"**" | b"<<"
        )
}

struct Level {
    /// Dıştaki bekleyen `?` sayısı.
    ternary: usize,
    byte: u8,
    block: bool,
    /// Açıldığı satırın girintisi.
    at: usize,
    switch: bool,
}

fn pretty(b: &[u8], v: &[Tok], st: &Style) -> Vec<u8> {
    let text = |t: &Tok| &b[t.at..t.end];
    let mut out: Vec<u8> = Vec::with_capacity(b.len() + b.len() / 3);
    let mut open: Vec<Level> = vec![];
    let (mut line, mut pending, mut hard) = (0usize, false, false);
    // Yorum olmayan önceki sözcük; `switch (…)` ayracı kapandı.
    let mut prev: Option<&Tok> = None;
    let (mut switch, mut switch_end) = (false, false);
    let mut ternary = 0usize;
    // Önceki işaretten sonra boşluk konacak.
    let mut roomy = false;
    for (i, t) in v.iter().enumerate() {
        let c = if t.kind == Kind::Punct { text(t) } else { b"" };
        let before = prev.map_or(&b""[..], text);
        let closing = matches!(c, b")" | b"]" | b"}");
        // Yorum, kendisinden sonraki sözcüğün hizasına gelir.
        let next = v[i..].iter().find(|t| !is_comment(t.kind));
        let lead = next.map_or(&b""[..], text);
        let inner = |label: bool| {
            open.last()
                .map_or(0, |o| o.at + 1 + usize::from(o.switch && !label))
        };
        let label = {
            let colon = v[i..]
                .iter()
                .filter(|t| !is_comment(t.kind))
                .nth(1)
                .is_some_and(|t| text(t) == b":");
            lead == b"case" || lead == b"default" && colon
        };
        if is_comment(t.kind) {
            if t.lines > 0 || hard {
                line = inner(label);
                st.line(
                    &mut out,
                    st.options.blank_lines && t.lines > 1 && !matches!(before, b"{" | b"(" | b"["),
                    line,
                );
            } else if t.ws && !out.is_empty() {
                out.push(b' ');
            }
            comment(&mut out, text(t), t.kind, st, line);
            hard = t.kind == Kind::Line;
            continue;
        }
        // Üçlü koşul ve iki terimli işleçlerin iki yanına, iki noktanın sağına boşluk konur.
        let follow = v[i + 1..]
            .iter()
            .find(|t| !is_comment(t.kind))
            .map_or(&b""[..], text);
        let value = prev.is_some_and(|p| match p.kind {
            Kind::Word => {
                !BEFORE_VALUE.contains(&before)
                    && ![&b"function"[..], b"yield", b"async", b"get", b"set"].contains(&before)
            }
            Kind::Punct => matches!(before, b")" | b"]"),
            _ => true,
        });
        let question = c == b"?" && !matches!(follow, b":" | b"(" | b")" | b"," | b"=" | b";" | b"");
        let binary = value && matches!(c, b"+" | b"-" | b"*" | b"/" | b"%" | b"**");
        let room = question || binary || c == b":" && ternary > 0;
        let empty = i > 0 && matches!(before, b"{") && c == b"}" && !is_comment(v[i - 1].kind);
        let tied = matches!(c, b")" | b"]" | b"," | b";" | b"." | b"?." | b"(" | b"[")
            || c != b"" && !closing && is_joint(c)
            || matches!(
                text(t),
                b"else"
                    | b"catch"
                    | b"finally"
                    | b"while"
                    | b"instanceof"
                    | b"in"
                    | b"of"
                    | b"as"
                    | b"from"
                    | b"satisfies"
            );
        let after_block = prev.is_some_and(|p| p.block && before == b"}") && t.kind == Kind::Word && !tied;
        let brk = !empty
            && (t.lines > 0
                || hard
                || pending && !(before == b"}" && tied)
                || c == b"}" && t.block
                || after_block);
        if brk && !out.is_empty() {
            line = if closing {
                open.last().map_or(0, |o| o.at)
            } else {
                let joint = prev.is_some_and(|p| p.kind == Kind::Punct) && is_joint(before)
                    || c != b"" && is_joint(c);
                inner(label) + usize::from(joint)
            };
            st.line(
                &mut out,
                st.options.blank_lines && t.lines > 1 && !closing && !matches!(before, b"{" | b"(" | b"["),
                line,
            );
        } else if i > 0 && !empty {
            let spaced = |t: &Tok| t.kind == Kind::Punct && is_spaced(text(t));
            let control = c == b"("
                && [&b"if"[..], b"for", b"while", b"switch", b"catch", b"with"].contains(&before)
                && !v[..i - 1]
                    .iter()
                    .rev()
                    .find(|t| !is_comment(t.kind))
                    .is_some_and(|t| matches!(text(t), b"." | b"?."));
            let joined = before == b"}" && t.kind == Kind::Word;
            let tight = matches!(c, b"," | b";");
            let shut = roomy && matches!(c, b")" | b"]");
            if !tight
                && (t.ws
                    || roomy && !shut
                    || room
                    || c == b"{" && prev.is_some_and(|p| p.kind == Kind::Word)
                    || control
                    || joined
                    || before == b","
                    || spaced(t)
                    || prev.is_some_and(spaced)
                    || c == b"{" && t.block && !matches!(before, b"(" | b"["))
            {
                out.push(b' ');
            }
        }
        out.extend_from_slice(text(t));
        (hard, pending) = (false, false);
        roomy = room || matches!(c, b":" | b";") || brk && matches!(c, b"|" | b"&");
        if question {
            ternary += 1;
        } else if c == b":" {
            ternary = ternary.saturating_sub(1);
        } else if c == b";" {
            ternary = 0;
        }
        match c {
            b"(" | b"[" | b"{" => {
                open.push(Level {
                    ternary: std::mem::take(&mut ternary),
                    byte: c[0],
                    block: t.block,
                    at: line,
                    switch: c == b"{" && switch_end,
                });
                pending = t.block;
                switch &= c != b"{";
            }
            b")" | b"]" | b"}" => {
                ternary = open.pop().map_or(0, |o| o.ternary);
                switch_end = c == b")" && switch && !open.iter().any(|o| o.byte == b'(');
            }
            b";" => pending = open.last().is_none_or(|o| o.block),
            _ => {}
        }
        if c != b")" {
            switch_end = false;
        }
        switch |= t.kind == Kind::Word && text(t) == b"switch" && !matches!(before, b"." | b"?.");
        prev = Some(t);
    }
    out
}

/// `*` ile hizalanmış belge yorumları yeni girintiye taşınır, diğerleri aynen kalır.
fn comment(out: &mut Vec<u8>, text: &[u8], kind: Kind, st: &Style, depth: usize) {
    let mut lines = text.split(|c| *c == b'\n');
    let starred = kind == Kind::Block
        && text
            .split(|c| *c == b'\n')
            .skip(1)
            .all(|l| l.trim_ascii_start().starts_with(b"*"));
    if !starred {
        out.extend_from_slice(text);
        return;
    }
    out.extend_from_slice(lines.next().unwrap_or_default().trim_ascii_end());
    for l in lines {
        st.newline(out, depth);
        out.push(b' ');
        out.extend_from_slice(l.trim_ascii());
    }
}

fn minify(b: &[u8], v: &[Tok]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut prev: Option<&Tok> = None;
    let (mut ws, mut lines) = (false, false);
    for t in v {
        ws |= t.ws;
        lines |= t.lines > 0;
        if dropped(b, t) {
            ws = true;
            // Satır sonu içeren yorum da satır sonu sayılır.
            lines |= b[t.at..t.end].contains(&b'\n');
            continue;
        }
        let text = &b[t.at..t.end];
        if let Some(p) = prev {
            let before = &b[p.at..p.end];
            let (left, right) = (p.kind == Kind::Punct, t.kind == Kind::Punct);
            // Bunların yanında satır sonu deyimi bitirmez.
            let open = left
                && (is_spaced(before)
                    || matches!(
                        before,
                        b"{" | b"(" | b"[" | b"," | b";" | b"." | b"?." | b"?" | b":"
                    ));
            let shut = right
                && (is_spaced(text)
                    || matches!(
                        text,
                        b"}" | b")" | b"]" | b"," | b";" | b"." | b"?." | b"?" | b":"
                    ));
            let hard = is_comment(p.kind) || is_comment(t.kind);
            let digits = p.kind == Kind::Word && before[0].is_ascii_digit() && text[0] == b'.';
            let words = is_word(text[0]) && (p.kind == Kind::Word || p.kind == Kind::Regex);
            let brackets = |s: &[u8]| matches!(s, b"{" | b"}" | b"(" | b")" | b"[" | b"]" | b"," | b";");
            let ops = left && right && !brackets(before) && !brackets(text)
                || t.kind == Kind::Regex && left && !brackets(before)
                || p.kind == Kind::Regex && right && !brackets(text)
                || text[0] == b'.' && right != left && before.ends_with(b"?");
            if lines && (hard || !(open || shut)) {
                out.push(b'\n');
            } else if ws && (words || digits || ops || hard) {
                out.push(b' ');
            }
        }
        out.extend_from_slice(text);
        prev = Some(t);
        (ws, lines) = (false, false);
    }
    out
}
