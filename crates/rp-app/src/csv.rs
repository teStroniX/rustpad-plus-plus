//! Ayrılmış değerler (CSV): kayıtların yeri, alanlara bölme, sıralama ve süzme.
use memchr::{memchr, memchr2};
use rp_search::{Cancel, Matcher};
use rp_text::Snapshot;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::ops::Range;

/// Kapanmayan bir tırnak en çok bu kadar okunur; sonra sıradan karakter sayılır.
const MAX_QUOTED: usize = 1 << 20;
/// Bu kadar kapanmayan tırnaktan sonra dosyada tırnağın özel anlamı yoktur.
const MAX_STRAY: usize = 20;
/// Bir kaydın ekranda ve sıralamada okunan bölümü.
pub const MAX_RECORD: usize = 256 << 10;

pub const DELIMITERS: [u8; 4] = [b',', b';', b'\t', b'|'];

/// Kayıtların başlangıçları. Tırnak içindeki satır sonu kaydı bölmez.
pub fn index(s: &Snapshot, delim: u8, cancel: &Cancel) -> Vec<usize> {
    enum In {
        Plain,
        /// Alanın açılış tırnağının yeri.
        Quoted(usize),
        /// Tırnaklı alanda bir tırnak görüldü: ikincisi gelirse kaçıştır, gelmezse alan bitti.
        Closing(usize),
    }
    let mut starts = if s.is_empty() { vec![] } else { vec![0] };
    let (mut from, mut prev, mut stray) = (0, b'\n', 0);
    'again: loop {
        let (mut pos, mut state) = (from, In::Plain);
        for chunk in s.chunks(from..s.len()) {
            if cancel.is_cancelled() {
                return starts;
            }
            let mut i = 0;
            while i < chunk.len() {
                match state {
                    In::Plain => {
                        let Some(n) = memchr2(b'\n', b'"', &chunk[i..]) else {
                            break;
                        };
                        let at = i + n;
                        let before = if at > 0 { chunk[at - 1] } else { prev };
                        if chunk[at] == b'\n' {
                            starts.push(pos + at + 1);
                        } else if stray < MAX_STRAY && (before == delim || before == b'\n') {
                            state = In::Quoted(pos + at);
                        }
                        i = at + 1;
                    }
                    In::Quoted(open) => {
                        let found = memchr(b'"', &chunk[i..]);
                        if pos + i + found.unwrap_or(chunk.len() - i) - open > MAX_QUOTED {
                            stray += 1;
                            (from, prev) = (open + 1, b'"');
                            continue 'again;
                        }
                        let Some(n) = found else { break };
                        state = In::Closing(open);
                        i += n + 1;
                    }
                    In::Closing(open) if chunk[i] == b'"' => {
                        state = In::Quoted(open);
                        i += 1;
                    }
                    In::Closing(_) => state = In::Plain,
                }
            }
            pos += chunk.len();
            prev = chunk[chunk.len() - 1];
        }
        let In::Quoted(open) = state else { break };
        stray += 1;
        (from, prev) = (open + 1, b'"');
    }
    // Sondaki satır sonu boş bir kayıt açmaz.
    starts.pop_if(|p| *p >= s.len());
    starts
}

/// Kaydın alanları; aralıklar tırnakları içerir.
pub fn split(record: &[u8], delim: u8) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut at = 0;
    loop {
        let mut from = at;
        if record.get(at) == Some(&b'"') {
            let mut i = at + 1;
            // Kapanış bulunamazsa tırnak sıradan karakterdir.
            while let Some(n) = memchr(b'"', &record[i..]) {
                i += n + 1;
                if record.get(i) != Some(&b'"') {
                    from = i;
                    break;
                }
                i += 1;
            }
        }
        let end = memchr(delim, &record[from..]).map_or(record.len(), |n| from + n);
        out.push(at..end);
        if end == record.len() {
            return out;
        }
        at = end + 1;
    }
}

/// Alanın tırnaksız değeri.
pub fn value(field: &[u8]) -> Cow<'_, str> {
    let inner = field
        .strip_prefix(b"\"")
        .and_then(|f| f.strip_suffix(b"\""))
        .filter(|_| field.len() > 1);
    match inner {
        Some(f) => String::from_utf8_lossy(f).replace("\"\"", "\"").into(),
        None => String::from_utf8_lossy(field),
    }
}

/// Satır sonu hariç kayıt.
pub fn record(s: &Snapshot, starts: &[usize], row: usize) -> (usize, Vec<u8>) {
    let Some(&from) = starts.get(row) else {
        return (s.len(), vec![]);
    };
    let to = starts.get(row + 1).copied().unwrap_or(s.len());
    let mut r = s.read(from..to.min(from + MAX_RECORD));
    if to - from <= MAX_RECORD {
        r.pop_if(|b| *b == b'\n');
        r.pop_if(|b| *b == b'\r');
    }
    (from, r)
}

/// İlk kayıtlarda en tutarlı sayıda alan veren ayırıcı.
pub fn detect(s: &Snapshot) -> u8 {
    let head = s.read(0..(64 << 10).min(s.len()));
    let score = |d: u8| {
        let mut counts = std::collections::HashMap::<usize, usize>::new();
        for line in head.split(|b| *b == b'\n').take(50).filter(|l| !l.is_empty()) {
            *counts.entry(split(line, d).len()).or_default() += 1;
        }
        let best = counts.into_iter().filter(|c| c.0 > 1).max_by_key(|c| (c.1, c.0));
        best.map_or((0, 0), |(fields, lines)| (lines, fields))
    };
    // Eşitlikte listede önce gelen kazanır.
    DELIMITERS
        .into_iter()
        .rev()
        .max_by_key(|d| score(*d))
        .unwrap_or(b',')
}

/// Sayı ya da tarih. Hem `1.234,56` hem `1,234.56` okunur; tek virgül ondalıktır.
pub fn number(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || t.len() > 40 {
        return None;
    }
    if let Some(d) = date(t) {
        return Some(d);
    }
    let t = t.trim_matches(['%', '₺', '$', '€', '£']).trim();
    let (sign, t) = match t.strip_prefix('-') {
        Some(t) => (-1.0, t),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    if !t.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',') {
        return None;
    }
    let (dots, commas) = (t.matches('.').count(), t.matches(',').count());
    let last = |c| t.rfind(c);
    let (decimal, group) = match (dots, commas) {
        (0, 0 | 1) => (',', '.'),
        (1, 0) => ('.', ','),
        (0, _) => ('.', ','),
        (_, 0) => (',', '.'),
        _ if last('.') > last(',') => ('.', ','),
        _ => (',', '.'),
    };
    let (whole, frac) = t.split_once(decimal).unwrap_or((t, ""));
    if whole.contains(group) {
        let mut parts = whole.split(group);
        let first = parts.next().is_some_and(|p| (1..=3).contains(&p.len()));
        if !first || !parts.all(|p| p.len() == 3) {
            return None;
        }
    }
    let mut plain = whole.replace(group, "");
    if !frac.is_empty() {
        plain = format!("{plain}.{frac}");
    }
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit() || b"eE+-.".contains(&b));
    (digits(&plain)).then(|| plain.parse::<f64>().ok().map(|n| sign * n))?
}

/// `gg.aa.yyyy`, `gg/aa/yyyy` ya da `yyyy-aa-gg`; ardından saat gelebilir.
fn date(t: &str) -> Option<f64> {
    let (day, time) = t.split_once([' ', 'T']).unwrap_or((t, ""));
    let sep = day.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(sep, '.' | '/' | '-') {
        return None;
    }
    let mut p = day.split(sep).map(|x| (x.len(), x.parse::<u32>().ok()));
    let (a, b, c) = (p.next()?, p.next()?, p.next()?);
    if p.next().is_some() || b.0 > 2 {
        return None;
    }
    let (y, mut m, mut d) = match (a.0, c.0) {
        (4, 1 | 2) => (a.1?, b.1?, c.1?),
        (1 | 2, 4) => (c.1?, b.1?, a.1?),
        _ => return None,
    };
    if m > 12 {
        (m, d) = (d, m);
    }
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut seconds = 0.0;
    if !time.is_empty() {
        let time = time.trim_end_matches('Z');
        let mut unit = 3600.0;
        for part in time.split(':') {
            seconds += part.parse::<f64>().ok().filter(|n| *n >= 0.0)? * unit;
            unit /= 60.0;
        }
    }
    Some(f64::from(y * 10_000 + m * 100 + d) * 100_000.0 + seconds)
}

#[derive(Debug, PartialEq)]
enum SortKey {
    Number(f64),
    Text(String),
    Empty,
}

impl SortKey {
    fn new(text: &str) -> Self {
        let t = text.trim();
        if t.is_empty() {
            return Self::Empty;
        }
        number(t).map_or_else(|| Self::Text(letters(t)), Self::Number)
    }
    /// Sayılar metinden önce gelir; boşlar yöne bakmadan sondadır.
    fn compare(&self, other: &Self, down: bool) -> Ordering {
        use SortKey::*;
        let o = match (self, other) {
            (Empty, Empty) => return Ordering::Equal,
            (Empty, _) => return Ordering::Greater,
            (_, Empty) => return Ordering::Less,
            (Number(a), Number(b)) => a.total_cmp(b),
            (Text(a), Text(b)) => a.cmp(b),
            (Number(_), Text(_)) => Ordering::Less,
            (Text(_), Number(_)) => Ordering::Greater,
        };
        if down { o.reverse() } else { o }
    }
}

/// Türkçe harfleri alfabedeki yerine koyan karşılaştırma metni.
fn letters(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars().flat_map(char::to_lowercase) {
        // Harf, kendinden önceki harfle başlayan bütün sözcüklerden sonradır.
        let before = match c {
            'ç' => 'c',
            'ğ' => 'g',
            'ı' => 'h',
            'ö' => 'o',
            'ş' => 's',
            'ü' => 'u',
            '\u{307}' => continue,
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push(before);
        out.push(char::MAX);
    }
    out
}

/// Bir sütuna göre sıralama.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    pub down: bool,
}

/// Süzülüp sıralanan kayıtlar. `first` ilk veri kaydı, `column` süzülen sütundur.
pub fn arrange(
    s: &Snapshot,
    starts: &[usize],
    delim: u8,
    first: usize,
    filter: Option<(&Matcher, Option<usize>)>,
    sort: Option<Sort>,
    cancel: &Cancel,
) -> Vec<u32> {
    let mut rows: Vec<u32> = match filter {
        None => (first as u32..starts.len() as u32).collect(),
        Some((m, column)) => {
            let mut rows = vec![];
            let mut row = 0;
            let begin = starts.get(first).copied().unwrap_or(s.len());
            let mut fields: Option<(usize, usize, Vec<Range<usize>>)> = None;
            m.for_each(s, begin..s.len(), cancel, &mut |r| {
                // Eşleşmeler sıralıdır; aranan kayıt öncekinden geride olmaz.
                row += starts[row..].partition_point(|p| *p <= r.start).max(1) - 1;
                if rows.last() == Some(&(row as u32)) {
                    return true;
                }
                if let Some(column) = column {
                    if fields.as_ref().is_none_or(|f| f.0 != row) {
                        let (at, rec) = record(s, starts, row);
                        fields = Some((row, at, split(&rec, delim)));
                    }
                    let inside = fields.as_ref().is_some_and(|(_, at, f)| {
                        f.get(column)
                            .is_some_and(|f| at + f.start <= r.start && r.end <= at + f.end)
                    });
                    if !inside {
                        return true;
                    }
                }
                rows.push(row as u32);
                true
            });
            rows
        }
    };
    let Some(sort) = sort else { return rows };
    let key = |row: u32| {
        let (_, rec) = record(s, starts, row as usize);
        let f = split(&rec, delim);
        f.get(sort.column)
            .map_or(SortKey::Empty, |f| SortKey::new(&value(&rec[f.clone()])))
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let part = rows.len().div_ceil(threads).max(4096);
    let mut keyed: Vec<(SortKey, u32)> = std::thread::scope(|t| {
        let jobs: Vec<_> = rows
            .chunks(part)
            .map(|rows| {
                t.spawn(move || {
                    let live = rows.iter().take_while(|_| !cancel.is_cancelled());
                    live.map(|r| (key(*r), *r)).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_default())
            .collect()
    });
    if cancel.is_cancelled() {
        return rows;
    }
    keyed.sort_by(|a, b| a.0.compare(&b.0, sort.down));
    rows.clear();
    rows.extend(keyed.into_iter().map(|k| k.1));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_search::Query;
    use rp_text::Buffer;

    fn snap(t: &str) -> Snapshot {
        Buffer::from_bytes(t.into()).snapshot()
    }
    fn table(t: &str) -> Vec<Vec<String>> {
        let s = snap(t);
        let starts = index(&s, b',', &Cancel::default());
        (0..starts.len())
            .map(|r| {
                let rec = record(&s, &starts, r).1;
                split(&rec, b',')
                    .into_iter()
                    .map(|f| value(&rec[f]).into_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn quotes_hold_delimiters_and_line_breaks() {
        let t = table("a,\"b, \"\"c\"\"\nd\",e\r\n1,,\n\nx\n");
        assert_eq!(
            t,
            vec![
                vec!["a", "b, \"c\"\nd", "e"],
                vec!["1", "", ""],
                vec![""],
                vec!["x"],
            ]
        );
        assert!(table("").is_empty());
    }

    #[test]
    fn stray_quotes_do_not_swallow_the_rest() {
        assert_eq!(
            table("5\" boru,x\n\"açık,y\nz,w"),
            vec![vec!["5\" boru", "x"], vec!["\"açık", "y"], vec!["z", "w"],]
        );
        // Kapanmayan tırnak çok uzarsa sıradan karakterdir; sonrası satır satır okunur.
        let long = format!("\"a\n{}\"b\n", "satır,1\n".repeat(150_000));
        assert_eq!(table(&long).len(), 150_002);
    }

    #[test]
    fn the_steady_delimiter_wins() {
        assert_eq!(detect(&snap("ad;tutar\nx;1,5\ny;2,5\n")), b';');
        assert_eq!(detect(&snap("a\tb, c\nd\te\n")), b'\t');
        assert_eq!(detect(&snap("a,b\n1,2\n")), b',');
        assert_eq!(detect(&snap("tek\nsütun\n")), b',');
    }

    #[test]
    fn numbers_and_dates_are_read_in_both_notations() {
        for (t, n) in [
            ("12", 12.0),
            ("-1.234,56", -1234.56),
            ("1,234.56", 1234.56),
            ("3,5", 3.5),
            ("1.234.567", 1234567.0),
            ("%15", 15.0),
            ("1 ₺", 1.0),
            ("1e3", 1000.0),
        ] {
            assert_eq!(number(t), Some(n), "{t}");
        }
        for t in ["", "abc", "1.23.4", "12a", "192.168.1.1", "-", "1-2"] {
            assert_eq!(number(t), None, "{t}");
        }
        assert!(number("31.12.2023") < number("01.01.2024"));
        assert!(number("2024-01-01 09:30") < number("2024-01-01T10:00:00Z"));
    }

    #[test]
    fn rows_are_filtered_and_sorted() {
        let s = snap("ad,tutar\nçilek,10\nceviz,9\n,\nIğdır,x\nelma,100\nzeytin,9\n");
        let c = Cancel::default();
        let starts = index(&s, b',', &c);
        let go = |filter, sort| arrange(&s, &starts, b',', 1, filter, sort, &c);
        let by = |column, down| Some(Sort { column, down });
        assert_eq!(go(None, None), [1, 2, 3, 4, 5, 6]);
        assert_eq!(go(None, by(1, false)), [2, 6, 1, 5, 4, 3]);
        assert_eq!(go(None, by(1, true)), [4, 5, 1, 2, 6, 3]);
        assert_eq!(go(None, by(0, false)), [2, 1, 5, 4, 6, 3]);
        let m = Matcher::new(&Query {
            pattern: "E".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(go(Some((&m, None)), None), [1, 2, 5, 6]);
        assert_eq!(go(Some((&m, Some(1))), None), [0u32; 0]);
        assert_eq!(go(Some((&m, Some(0))), by(1, true)), [5, 1, 2, 6]);
    }
}
