//! Değiştirme metninin açılması.
use crate::pattern::Compiled;
use crate::scan::{CONTEXT, Scan, Source};
use regex_automata::util::captures::Captures;
use regex_automata::{Anchored, Input, PatternID};
use rp_text::Edit;
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
enum Part {
    Text(Vec<u8>),
    Group(usize),
}

pub(crate) fn replace_all<S: Source>(scan: &Scan<S>, range: Range<usize>, text: &str) -> Option<Vec<Edit>> {
    let parts = parse(scan.c, text);
    let mut caps = scan.c.re.create_captures();
    let mut edits = vec![];
    scan.each(range, &mut |m| {
        edits.push(Edit {
            insert: build(scan.c, scan.src, m.clone(), &parts, &mut caps),
            range: m,
        });
        true
    });
    (!scan.cancel.is_cancelled()).then_some(edits)
}

pub(crate) fn expand<S: Source>(c: &Compiled, src: &S, m: Range<usize>, text: &str) -> Vec<u8> {
    build(c, src, m, &parse(c, text), &mut c.re.create_captures())
}

fn build<S: Source>(c: &Compiled, src: &S, m: Range<usize>, parts: &[Part], caps: &mut Captures) -> Vec<u8> {
    match parts {
        [] => return vec![],
        [Part::Text(t)] => return t.clone(),
        _ => {}
    }
    let base = m.start.saturating_sub(CONTEXT);
    let hay = src.load(base..src.len().min(m.end + CONTEXT));
    if parts.iter().any(|p| matches!(p, Part::Group(g) if *g > 0)) {
        // Aralık eşleşmenin kendisiyle sınırlı; motor aynı yolu yeniden bulur.
        let input = Input::new(&*hay)
            .span(m.start - base..m.end - base)
            .anchored(Anchored::Yes);
        c.re.search_captures(&input, caps);
    }
    let mut out = vec![];
    for p in parts {
        match p {
            Part::Text(t) => out.extend_from_slice(t),
            Part::Group(0) => out.extend_from_slice(&hay[m.start - base..m.end - base]),
            Part::Group(g) => {
                if let Some(s) = caps.get_group(*g) {
                    out.extend_from_slice(&hay[s.start..s.end]);
                }
            }
        }
    }
    out
}

fn parse(c: &Compiled, text: &str) -> Vec<Part> {
    if c.literal {
        return vec![Part::Text(text.as_bytes().to_vec())];
    }
    let groups = c.re.group_info().group_len(PatternID::ZERO);
    let named = |name: &str| match name.parse::<usize>() {
        Ok(n) => (n < groups).then_some(n),
        Err(_) => c.re.group_info().to_index(PatternID::ZERO, name),
    };
    let mut parts = vec![];
    let mut lit = vec![];
    let mut rest = text;
    while let Some(i) = rest.find(['$', '\\']) {
        lit.extend_from_slice(&rest.as_bytes()[..i]);
        let dollar = rest.as_bytes()[i] == b'$';
        let tail = &rest[i + 1..];
        let mut group = None;
        // (yazılacak bayt, işaretten sonra tüketilen bayt sayısı)
        let mut plain = (if dollar { b'$' } else { b'\\' }, 0);
        match tail.as_bytes().first() {
            Some(b'$') => plain = (b'$', 1),
            Some(b'{') if dollar => {
                group = tail
                    .find('}')
                    .and_then(|end| Some((named(&tail[1..end])?, end + 1)));
            }
            Some(b'0'..=b'9') => {
                // `$12`, 12. grup yoksa 1. grup ve ardından "2" demektir.
                let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
                group = (1..=digits).rev().find_map(|n| Some((named(&tail[..n])?, n)));
            }
            Some(b'n') if !dollar => plain = (b'\n', 1),
            Some(b'r') if !dollar => plain = (b'\r', 1),
            Some(b't') if !dollar => plain = (b'\t', 1),
            Some(b'\\') if !dollar => plain = (b'\\', 1),
            _ => {}
        }
        let used = match group {
            Some((g, used)) => {
                if !lit.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut lit)));
                }
                parts.push(Part::Group(g));
                used
            }
            None => {
                lit.push(plain.0);
                plain.1
            }
        };
        rest = &tail[used..];
    }
    lit.extend_from_slice(rest.as_bytes());
    if !lit.is_empty() {
        parts.push(Part::Text(lit));
    }
    parts
}
