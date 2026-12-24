//! Değiştirme metninin açılması.
use crate::merge::Merger;
use crate::pattern::Compiled;
use crate::scan::{CONTEXT, Scan, Source};
use crate::{Replacement, Replacements};
use regex_automata::util::captures::Captures;
use regex_automata::{Anchored, Input, PatternID};
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
enum Part {
    Text(Vec<u8>),
    Group(usize),
}

/// `positions`, belge konumlarını değiştirme sonrasına taşır; sıra aynen korunur.
pub(crate) fn replace_all<S: Source>(
    scan: &Scan<S>,
    range: Range<usize>,
    text: &str,
    positions: &[usize],
    max: usize,
) -> Option<Replacements> {
    let each = |f: &mut dyn FnMut(Range<usize>)| {
        scan.each(range, &mut |m| {
            f(m);
            true
        });
    };
    replace(scan, each, text, false, positions, max, &mut |_| {})
}

/// `replace_all` gibi, ama yalnızca verilen eşleşmeleri; yeni metinlerin yerlerini de verir.
pub(crate) fn replace_ranges<S: Source>(
    scan: &Scan<S>,
    ranges: &[Range<usize>],
    with: &Replacement,
    positions: &[usize],
    max: usize,
) -> Option<(Replacements, Vec<Range<usize>>)> {
    let each = |f: &mut dyn FnMut(Range<usize>)| {
        for r in ranges {
            if scan.cancel.is_cancelled() {
                return;
            }
            f(r.clone());
        }
    };
    let mut places = Vec::with_capacity(ranges.len());
    let done = replace(
        scan,
        each,
        &with.text,
        with.preserve_case,
        positions,
        max,
        &mut |r| {
            places.push(r);
        },
    )?;
    Some((done, places))
}

fn replace<S: Source>(
    scan: &Scan<S>,
    each: impl FnOnce(&mut dyn FnMut(Range<usize>)),
    text: &str,
    preserve_case: bool,
    positions: &[usize],
    max: usize,
    placed: &mut dyn FnMut(Range<usize>),
) -> Option<Replacements> {
    let parts = parse(scan.c, text);
    let mut caps = scan.c.re.create_captures();
    let mut out = Merger::new(scan.src, max);
    let mut insert = vec![];
    let mut count = 0;
    let mut mapped = positions.to_vec();
    let mut order: Vec<usize> = (0..positions.len()).collect();
    order.sort_unstable_by_key(|&i| positions[i]);
    let mut order = order.into_iter().peekable();
    let mut shift = 0isize;
    each(&mut |m| {
        insert.clear();
        build(scan.c, scan.src, m.clone(), &parts, &mut caps, &mut insert);
        if preserve_case {
            insert = keep_case(&scan.src.load(m.clone()), std::mem::take(&mut insert));
        }
        // Eşleşmenin içindeki konum başına gider; sonundaki konum değiştirmenin sonunda kalır.
        while let Some(i) = order.next_if(|&i| positions[i] < m.end || positions[i] <= m.start) {
            mapped[i] = positions[i].min(m.start).saturating_add_signed(shift);
        }
        let start = m.start.saturating_add_signed(shift);
        placed(start..start + insert.len());
        shift += insert.len() as isize - m.len() as isize;
        count += 1;
        out.push(m, &insert);
    });
    for i in order {
        mapped[i] = positions[i].saturating_add_signed(shift);
    }
    (!scan.cancel.is_cancelled()).then(|| Replacements {
        edits: out.finish(),
        count,
        positions: mapped,
    })
}

/// Eşleşmenin harf düzenini yeni metne uygular: tümü büyük, tümü küçük ya da baş harfi büyük.
/// `-` veya `_` ile ayrılmış parça sayısı aynıysa her parça kendi düzenini alır.
pub(crate) fn keep_case(found: &[u8], new: Vec<u8>) -> Vec<u8> {
    let (Ok(found), Ok(text)) = (std::str::from_utf8(found), std::str::from_utf8(&new)) else {
        return new;
    };
    for sep in ['-', '_'] {
        let n = found.matches(sep).count();
        if n > 0 && n == text.matches(sep).count() {
            let parts = found.split(sep).zip(text.split(sep));
            let parts: Vec<_> = parts.map(|(f, t)| case_like(f, t)).collect();
            return parts.join(sep.encode_utf8(&mut [0; 4])).into_bytes();
        }
    }
    case_like(found, text).into_bytes()
}

fn case_like(found: &str, text: &str) -> String {
    let mut letters = found.chars().filter(|c| c.is_lowercase() || c.is_uppercase());
    let Some(first) = letters.next() else {
        return text.to_owned();
    };
    let (mut upper, mut lower, mut more) = (first.is_uppercase(), first.is_lowercase(), false);
    for c in letters {
        more = true;
        upper &= c.is_uppercase();
        lower &= c.is_lowercase();
    }
    let head = |up: bool| {
        let mut c = text.chars();
        let first: String = match c.next() {
            Some(f) if up => f.to_uppercase().collect(),
            Some(f) => f.to_lowercase().collect(),
            None => String::new(),
        };
        first + c.as_str()
    };
    match () {
        () if upper && more => text.to_uppercase(),
        () if lower && more => text.to_lowercase(),
        // Karışık düzende (`fooBar`) yalnızca ilk harf uyar.
        () => head(found.chars().next().is_some_and(char::is_uppercase)),
    }
}

pub(crate) fn expand<S: Source>(c: &Compiled, src: &S, m: Range<usize>, text: &str) -> Vec<u8> {
    let mut out = vec![];
    build(c, src, m, &parse(c, text), &mut c.re.create_captures(), &mut out);
    out
}

fn build<S: Source>(
    c: &Compiled,
    src: &S,
    m: Range<usize>,
    parts: &[Part],
    caps: &mut Captures,
    out: &mut Vec<u8>,
) {
    match parts {
        [] => return,
        [Part::Text(t)] => return out.extend_from_slice(t),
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
