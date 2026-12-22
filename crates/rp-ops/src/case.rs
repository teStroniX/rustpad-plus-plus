//! Harf dönüşümleri. Geçersiz UTF-8 baytları olduğu gibi kalır.
use crate::Op;
use crate::lines::Outcome;
use crate::map::Mapper;
use rp_text::{Edit, Selection, Snapshot};
use std::ops::Range;

/// Seçili bayt aralıkları; sıralı, çakışanlar birleşik.
pub(crate) fn selected(sels: &[Selection]) -> Vec<Range<usize>> {
    let mut v: Vec<_> = sels
        .iter()
        .filter(|x| !x.is_empty())
        .map(Selection::range)
        .collect();
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = vec![];
    for r in v {
        match out.last_mut() {
            Some(p) if r.start < p.end => p.end = p.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

pub(crate) fn convert(s: &Snapshot, sels: &[Selection], op: Op) -> Outcome {
    let mut edits = vec![];
    for range in selected(sels) {
        let old = s.read(range.clone());
        let mut new = Vec::with_capacity(old.len());
        let mut in_word = false;
        for part in old.utf8_chunks() {
            let text = part.valid();
            let done = match op {
                Op::Upper => text.to_uppercase(),
                Op::Lower => lower(text),
                Op::TitleCase => title(text, &mut in_word),
                _ => invert(text),
            };
            new.extend_from_slice(done.as_bytes());
            new.extend_from_slice(part.invalid());
        }
        if new != old {
            edits.push(Edit { range, insert: new });
        }
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    (edits, sels)
}

fn lower(text: &str) -> String {
    text.split('İ')
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("i")
}

fn push_lower(c: char, out: &mut String) {
    if c == 'İ' {
        out.push('i');
    } else {
        out.extend(c.to_lowercase());
    }
}

/// Kesme işareti sözcüğü bölmez: "ankara'da" → "Ankara'da".
fn title(text: &str, in_word: &mut bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            if *in_word {
                push_lower(c, &mut out);
            } else {
                out.extend(c.to_uppercase());
            }
            *in_word = true;
        } else {
            *in_word &= matches!(c, '\'' | '’' | '\u{300}'..='\u{36F}');
            out.push(c);
        }
    }
    out
}

fn invert(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_uppercase() {
            push_lower(c, &mut out);
        } else {
            out.extend(c.to_uppercase());
        }
    }
    out
}
