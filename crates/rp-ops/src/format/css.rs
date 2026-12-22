//! CSS, SCSS ve Less.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Word,
    Text,
    /// `/* … */`
    Block,
    /// `// …`
    Line,
    Punct,
}

struct Tok {
    kind: Kind,
    at: usize,
    end: usize,
    /// Önündeki boşluk ve satır sonu sayısı.
    ws: bool,
    lines: usize,
}

fn lex(b: &[u8], scss: bool) -> Result<Vec<Tok>, Error> {
    let mut v: Vec<Tok> = vec![];
    let mut i = 0;
    loop {
        let (at, lines) = skip_ws(b, i);
        let ws = at > i;
        let Some(&c) = b.get(at) else { return Ok(v) };
        let (kind, end) = match c {
            b'"' | b'\'' => (Kind::Text, quoted_end(b, at)?),
            b'/' if b.get(at + 1) == Some(&b'*') => {
                (Kind::Block, find(b, at + 2, b"*/").ok_or((at, OPEN_COMMENT))? + 2)
            }
            b'/' if scss && b.get(at + 1) == Some(&b'/') => (Kind::Line, line_end(b, at)),
            b'{' | b'}' | b';' | b',' | b':' | b'(' | b')' | b'>' | b'+' | b'~' => (Kind::Punct, at + 1),
            _ => (Kind::Word, word_end(b, at, scss)?),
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

fn word_end(b: &[u8], at: usize, scss: bool) -> Result<usize, Error> {
    // Tırnaksız `url(…)` içinde `;`, `//` ve `:` olağan karakterdir.
    if starts_with_ci(&b[at..], b"url(") {
        let (from, _) = skip_ws(b, at + 4);
        if !matches!(b.get(from), Some(b'"' | b'\'')) {
            return find(b, from, b")").map(|i| i + 1).ok_or((at, UNCLOSED));
        }
    }
    let mut i = at;
    while let Some(&c) = b.get(i) {
        match c {
            b'\\' => i += 1 + usize::from(i + 1 < b.len()),
            // `#{…}` ve `@{…}` sözcüğün parçasıdır.
            b'#' | b'@' if b.get(i + 1) == Some(&b'{') => {
                i = find(b, i, b"}").ok_or((i, UNCLOSED))? + 1;
            }
            b'"' | b'\'' | b'{' | b'}' | b';' | b',' | b':' | b'(' | b')' | b'>' | b'+' | b'~' => break,
            b'/' if i > at && (b.get(i + 1) == Some(&b'*') || scss && b.get(i + 1) == Some(&b'/')) => break,
            _ if is_ws(c) => break,
            _ => i += 1,
        }
    }
    Ok(i)
}

const UNCLOSED: Cause = ("ayraç kapatılmamış", "unclosed bracket");
const EXTRA: Cause = ("fazladan kapanış ayracı", "unexpected closing bracket");

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Selector,
    AtRule,
    /// `:` konumunun sözcük sırası ile bildirim.
    Decl(Option<usize>),
}

/// Bölümün türü: `{` ile bitiyorsa seçici, yoksa bildirim.
fn role(b: &[u8], v: &[Tok], from: usize) -> Role {
    let second = (from + 1..v.len()).find(|k| !is_comment(v[*k].kind));
    let colon = second.filter(|k| b[v[*k].at] == b':' && v[*k].kind == Kind::Punct);
    if b[v[from].at] == b'@' && b.get(v[from].at + 1) != Some(&b'{') && colon.is_none() {
        return Role::AtRule;
    }
    let mut parens = 0usize;
    for t in &v[from..] {
        match b[t.at] {
            _ if t.kind != Kind::Punct => {}
            b'(' => parens += 1,
            b')' => parens = parens.saturating_sub(1),
            b'{' if parens == 0 => return Role::Selector,
            b';' | b'}' if parens == 0 => break,
            _ => {}
        }
    }
    // `&:extend(…)` gibi yapılar bildirim değildir; ad tek bir yalın sözcüktür.
    let name = &b[v[from].at..v[from].end];
    let plain = name.iter().all(|c| {
        c.is_ascii_alphanumeric()
            || !c.is_ascii()
            || matches!(c, b'-' | b'_' | b'$' | b'@' | b'*' | b'#' | b'{' | b'}')
    });
    Role::Decl(colon.filter(|_| plain && v[from].kind == Kind::Word))
}

pub(super) fn reformat(b: &[u8], scss: bool, style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let v = lex(b, scss)?;
    let out = match style {
        Some(st) => pretty(b, &v, st)?,
        None => minify(b, &v),
    };
    let words = |b: &[u8], v: &[Tok]| -> Vec<Vec<u8>> {
        v.iter()
            .filter(|t| style.is_some() || !is_comment(t.kind))
            .map(|t| b[t.at..t.end].to_vec())
            .collect()
    };
    if lex(&out, scss).is_ok_and(|w| words(&out, &w) == words(b, &v)) {
        Ok(out)
    } else {
        Err((0, UNSAFE))
    }
}

fn is_comment(k: Kind) -> bool {
    matches!(k, Kind::Block | Kind::Line)
}

fn pretty(b: &[u8], v: &[Tok], st: &Style) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(b.len() + b.len() / 4);
    let (mut depth, mut parens) = (0usize, 0usize);
    // Yeni bölüm bekleniyor; `brk` bir sonraki sözcükten önceki satır sonu.
    let (mut start, mut brk, mut blank) = (true, false, false);
    let mut now = Role::Selector;
    let mut prev = b' ';
    let mut after_line = false;
    for (i, t) in v.iter().enumerate() {
        let text = &b[t.at..t.end];
        let c = if t.kind == Kind::Punct { text[0] } else { b'a' };
        let gap = st.options.blank_lines && t.lines > 1 && prev != b'{';
        if is_comment(t.kind) {
            if t.lines == 0 && i > 0 {
                if t.ws || start {
                    out.push(b' ');
                }
            } else if start {
                st.line(&mut out, gap || blank, depth);
                brk = true;
            } else {
                st.line(&mut out, false, depth + 1);
            }
            blank &= t.lines == 0;
            out.extend_from_slice(text);
            after_line = t.kind == Kind::Line;
            prev = b'/';
            continue;
        }
        if c == b'}' {
            if depth == 0 || parens > 0 {
                return Err((t.at, EXTRA));
            }
            depth -= 1;
            if prev != b'{' {
                st.line(&mut out, false, depth);
            }
            out.push(c);
            (start, brk, blank, prev, after_line) =
                (true, true, depth == 0 && st.options.css_rule_gap, c, false);
            continue;
        }
        if start && c != b';' {
            now = role(b, v, i);
            let chained = prev == b'}' && text.eq_ignore_ascii_case(b"@else");
            if chained {
                out.push(b' ');
            } else if brk || after_line || t.lines > 0 {
                st.line(&mut out, gap || blank, depth);
            }
            (start, brk, blank) = (false, false, false);
        } else {
            let top = parens == 0;
            let colon = now == Role::Decl(Some(i));
            let after_colon = i > 0 && now == Role::Decl(Some(i - 1));
            let combinator = |c| now == Role::Selector && top && matches!(c, b'>' | b'+' | b'~');
            let level = depth
                + if parens > 0 {
                    parens - usize::from(c == b')')
                } else {
                    1
                };
            if after_line {
                st.line(&mut out, false, level);
            } else if matches!(c, b';' | b',') || colon {
            } else if prev == b',' && now == Role::Selector && top {
                st.line(&mut out, false, depth);
            } else if t.lines > 0 && now != Role::Selector && c != b'{' && !after_colon {
                st.line(&mut out, false, level);
            } else if t.ws && !(prev == b'(' || c == b')')
                || matches!(prev, b',')
                || c == b'{'
                || after_colon
                || combinator(c)
                || combinator(prev)
            {
                out.push(b' ');
            }
        }
        out.extend_from_slice(text);
        after_line = false;
        prev = c;
        match c {
            b'{' if parens == 0 => {
                depth += 1;
                (start, brk) = (true, true);
            }
            b';' if parens == 0 => (start, brk) = (true, true),
            b'(' => parens += 1,
            b')' => parens = parens.checked_sub(1).ok_or((t.at, EXTRA))?,
            _ => {}
        }
    }
    if depth > 0 || parens > 0 {
        return Err((b.len(), UNCLOSED));
    }
    Ok(out)
}

fn minify(b: &[u8], v: &[Tok]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut parens = 0usize;
    let mut start = true;
    let mut now = Role::Selector;
    let mut prev = b'{';
    // Son yazılandan beri görülen boşluk ve silinen yorum.
    let (mut ws, mut dropped) = (false, false);
    for (i, t) in v.iter().enumerate() {
        let text = &b[t.at..t.end];
        ws |= t.ws;
        if is_comment(t.kind) {
            if text.starts_with(b"/*!") {
                if ws && !start {
                    out.push(b' ');
                }
                out.extend_from_slice(text);
                (ws, dropped) = (false, false);
            } else {
                // Satır yorumu satır sonuyla biter, yani boşluktur.
                ws |= t.kind == Kind::Line;
                dropped = true;
            }
            continue;
        }
        let c = if t.kind == Kind::Punct { text[0] } else { b'a' };
        if start && !matches!(c, b'}' | b';') {
            now = role(b, v, i);
            start = false;
        }
        let tight = |c| matches!(c, b'{' | b'}' | b';' | b',');
        let colon = now == Role::Decl(Some(i)) || (prev == b':' && was_colon(v, i, now));
        let combinator = |c| now == Role::Selector && parens == 0 && matches!(c, b'>' | b'+' | b'~');
        let glue = tight(c)
            || tight(prev)
            || prev == b'('
            || c == b')'
            || colon
            || combinator(c)
            || combinator(prev);
        if !glue {
            if ws {
                out.push(b' ');
            } else if dropped {
                // `a/**/b` tek sözcük olmasın.
                out.extend_from_slice(b"/**/");
            }
        }
        (ws, dropped) = (false, false);
        out.extend_from_slice(text);
        prev = c;
        match c {
            b'(' => parens += 1,
            b')' => parens = parens.saturating_sub(1),
            b'{' | b'}' | b';' if parens == 0 => start = true,
            _ => {}
        }
    }
    out
}

/// `i`'den önceki yorum olmayan sözcük, bildirimin `:` işareti mi?
fn was_colon(v: &[Tok], i: usize, now: Role) -> bool {
    let before = v[..i].iter().rposition(|t| !is_comment(t.kind));
    before.is_some_and(|k| now == Role::Decl(Some(k)))
}
