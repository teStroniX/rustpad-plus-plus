//! JSON biçimlendirme. Değerler ayrıştırılıp yeniden yazılmaz, yalnızca aradaki boşluk değişir:
//! anahtar sırası, yinelenen anahtarlar, sayı yazımı ve kaçış dizileri aynen kalır.
use crate::OpContext;
use crate::case::selected;
use crate::lines::{Outcome, eol_bytes};
use crate::map::Mapper;
use rp_text::{Edit, Selection, Snapshot};

/// `pretty` yoksa sıkıştırır. Baştaki ve sondaki boşluklara dokunulmaz.
pub(crate) fn convert(
    s: &Snapshot,
    sels: &[Selection],
    pretty: Option<&OpContext>,
) -> Result<Outcome, String> {
    let mut scopes = selected(sels);
    if scopes.is_empty() {
        scopes.push(0..s.len());
    }
    let style = pretty.map(|c| Style {
        indent: c.tab_width,
        eol: eol_bytes(c.eol),
    });
    let mut edits = vec![];
    for scope in scopes {
        let data = s.read(scope.clone());
        let from = data.iter().position(|&b| !is_ws(b)).unwrap_or(data.len());
        let to = data.iter().rposition(|&b| !is_ws(b)).map_or(from, |i| i + 1);
        let new = reformat(&data[from..to], style.as_ref()).map_err(|(at, msg)| {
            let pos = scope.start + from + at;
            let line = s.line_of(pos);
            let before = s.read(s.line_start(line).unwrap_or(0)..pos);
            let column = String::from_utf8_lossy(&before).chars().count() + 1;
            format!("satır {}, sütun {column}: {msg}", line + 1)
        })?;
        if new != data[from..to] {
            edits.push(Edit {
                range: scope.start + from..scope.start + to,
                insert: new,
            });
        }
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    Ok((edits, sels))
}

pub(crate) struct Style {
    pub indent: usize,
    pub eol: &'static [u8],
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    Value,
    /// `[` veya `{` sonrası: öğe ya da kapanış.
    FirstOrEnd,
    Key,
    Colon,
    CommaOrEnd,
}

type Error = (usize, &'static str);

/// Özyinelemesizdir; iç içe derinlik sınırı yoktur. Hata, girdideki konumla döner.
pub(crate) fn reformat(b: &[u8], style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(b.len());
    let newline = |out: &mut Vec<u8>, depth: usize| {
        if let Some(st) = style {
            out.extend_from_slice(st.eol);
            out.resize(out.len() + depth * st.indent, b' ');
        }
    };
    // `true`: nesne, `false`: dizi.
    let mut stack: Vec<bool> = vec![];
    let mut expect = Expect::Value;
    let mut i = 0;
    loop {
        while b.get(i).is_some_and(|&c| is_ws(c)) {
            i += 1;
        }
        let done = stack.is_empty() && expect == Expect::CommaOrEnd;
        let Some(&c) = b.get(i) else {
            return if done {
                Ok(out)
            } else {
                Err((i, "içerik beklenmedik yerde bitiyor"))
            };
        };
        if done {
            return Err((i, "JSON değerinden sonra fazladan içerik var"));
        }
        let object = stack.last() == Some(&true);
        if matches!(c, b'}' | b']') && matches!(expect, Expect::FirstOrEnd | Expect::CommaOrEnd) {
            if object != (c == b'}') {
                return Err((i, "kapanan ayraç açılanla eşleşmiyor"));
            }
            stack.pop();
            if expect == Expect::CommaOrEnd {
                newline(&mut out, stack.len());
            }
            out.push(c);
            i += 1;
            expect = Expect::CommaOrEnd;
            continue;
        }
        if expect == Expect::FirstOrEnd {
            newline(&mut out, stack.len());
            expect = if object { Expect::Key } else { Expect::Value };
        }
        match expect {
            Expect::Colon => {
                if c != b':' {
                    return Err((i, "\":\" bekleniyordu"));
                }
                out.push(b':');
                if style.is_some() {
                    out.push(b' ');
                }
                i += 1;
                expect = Expect::Value;
            }
            Expect::CommaOrEnd => {
                if c != b',' {
                    let msg = if object {
                        "\",\" veya \"}\" bekleniyordu"
                    } else {
                        "\",\" veya \"]\" bekleniyordu"
                    };
                    return Err((i, msg));
                }
                out.push(b',');
                newline(&mut out, stack.len());
                i += 1;
                expect = if object { Expect::Key } else { Expect::Value };
            }
            Expect::Key => {
                if c != b'"' {
                    return Err((i, "tırnak içinde anahtar bekleniyordu"));
                }
                let end = string_end(b, i)?;
                out.extend_from_slice(&b[i..end]);
                i = end;
                expect = Expect::Colon;
            }
            Expect::Value | Expect::FirstOrEnd => {
                if matches!(c, b'{' | b'[') {
                    stack.push(c == b'{');
                    out.push(c);
                    i += 1;
                    expect = Expect::FirstOrEnd;
                    continue;
                }
                let end = scalar_end(b, i)?;
                out.extend_from_slice(&b[i..end]);
                i = end;
                expect = Expect::CommaOrEnd;
            }
        }
    }
}

fn scalar_end(b: &[u8], i: usize) -> Result<usize, Error> {
    match b[i] {
        b'"' => return string_end(b, i),
        b'-' | b'0'..=b'9' => return number_end(b, i),
        _ => {}
    }
    [&b"true"[..], b"false", b"null"]
        .iter()
        .find(|w| b[i..].starts_with(w))
        .map(|w| i + w.len())
        .ok_or((i, "değer bekleniyordu"))
}

fn string_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let mut i = start + 1;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => return Ok(i + 1),
            0..=0x1F => return Err((i, "metin içinde kaçışsız denetim karakteri")),
            b'\\' => {
                i += match b.get(i + 1) {
                    Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => 2,
                    Some(b'u')
                        if b.get(i + 2..i + 6)
                            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) =>
                    {
                        6
                    }
                    _ => return Err((i, "geçersiz kaçış dizisi")),
                }
            }
            _ => i += 1,
        }
    }
    Err((start, "metin kapatılmamış"))
}

fn number_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let bad = (start, "geçersiz sayı");
    let mut i = start + usize::from(b[start] == b'-');
    let n = digits(i);
    if n == 0 || (n > 1 && b[i] == b'0') {
        return Err(bad);
    }
    i += n;
    if b.get(i) == Some(&b'.') {
        let n = digits(i + 1);
        if n == 0 {
            return Err(bad);
        }
        i += 1 + n;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let n = digits(i);
        if n == 0 {
            return Err(bad);
        }
        i += n;
    }
    Ok(i)
}
