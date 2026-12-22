//! JSON biçimlendirme. Değerler ayrıştırılıp yeniden yazılmaz, yalnızca aradaki boşluk değişir:
//! anahtar sırası, yinelenen anahtarlar, sayı yazımı ve kaçış dizileri aynen kalır.
use super::{Error, Style};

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

/// Özyinelemesizdir; iç içe derinlik sınırı yoktur. Hata, girdideki konumla döner.
pub(crate) fn reformat(b: &[u8], style: Option<&Style>) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(b.len());
    let newline = |out: &mut Vec<u8>, depth: usize| {
        if let Some(st) = style {
            st.newline(out, depth);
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
                Err((i, ("içerik beklenmedik yerde bitiyor", "unexpected end of input")))
            };
        };
        if done {
            return Err((
                i,
                (
                    "JSON değerinden sonra fazladan içerik var",
                    "extra content after the JSON value",
                ),
            ));
        }
        let object = stack.last() == Some(&true);
        if matches!(c, b'}' | b']') && matches!(expect, Expect::FirstOrEnd | Expect::CommaOrEnd) {
            if object != (c == b'}') {
                return Err((
                    i,
                    (
                        "kapanan ayraç açılanla eşleşmiyor",
                        "closing bracket does not match the opening one",
                    ),
                ));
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
            // Az önce açılan dizi kısaysa kapanışına dek tek satırda yazılır.
            if !object && let Some(end) = style.and_then(|st| short_array(b, i, st, &mut out)) {
                stack.pop();
                i = end;
                expect = Expect::CommaOrEnd;
                continue;
            }
            newline(&mut out, stack.len());
            expect = if object { Expect::Key } else { Expect::Value };
        }
        match expect {
            Expect::Colon => {
                if c != b':' {
                    return Err((i, ("\":\" bekleniyordu", "expected \":\"")));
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
                        ("\",\" veya \"}\" bekleniyordu", "expected \",\" or \"}\"")
                    } else {
                        ("\",\" veya \"]\" bekleniyordu", "expected \",\" or \"]\"")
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
                    return Err((i, ("tırnak içinde anahtar bekleniyordu", "expected a quoted key")));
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

/// Tek satırdaki dizinin en uzun hâli.
const SHORT_ARRAY: usize = 80;

/// `[` sonrasındaki öğeler basit ve kısaysa kapanışıyla birlikte yazar; dizinin sonunu döndürür.
fn short_array(b: &[u8], mut i: usize, st: &Style, out: &mut Vec<u8>) -> Option<usize> {
    let from = out.len();
    let mut line = || loop {
        let end = scalar_end(b, i).ok()?;
        out.extend_from_slice(&b[i..end]);
        i = end;
        while b.get(i).is_some_and(|&c| is_ws(c)) {
            i += 1;
        }
        let c = *b.get(i)?;
        i += 1;
        if out.len() - from > SHORT_ARRAY {
            return None;
        }
        match c {
            b']' => {
                out.push(c);
                return Some(i);
            }
            b',' => out.extend_from_slice(b", "),
            _ => return None,
        }
        while b.get(i).is_some_and(|&c| is_ws(c)) {
            i += 1;
        }
        b.get(i)?;
    };
    let end = if st.options.json_short_arrays {
        line()
    } else {
        None
    };
    if end.is_none() {
        out.truncate(from);
    }
    end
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
        .ok_or((i, ("değer bekleniyordu", "expected a value")))
}

fn string_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let mut i = start + 1;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => return Ok(i + 1),
            0..=0x1F => {
                return Err((
                    i,
                    (
                        "metin içinde kaçışsız denetim karakteri",
                        "unescaped control character in string",
                    ),
                ));
            }
            b'\\' => {
                i += match b.get(i + 1) {
                    Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => 2,
                    Some(b'u')
                        if b.get(i + 2..i + 6)
                            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) =>
                    {
                        6
                    }
                    _ => return Err((i, ("geçersiz kaçış dizisi", "invalid escape sequence"))),
                }
            }
            _ => i += 1,
        }
    }
    Err((start, ("metin kapatılmamış", "unterminated string")))
}

fn number_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let bad = (start, ("geçersiz sayı", "invalid number"));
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
