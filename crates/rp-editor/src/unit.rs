//! Bayt dizisini imlecin durabileceği en küçük parçalara (grafem, geçersiz bayt, kontrol karakteri) böler.
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Bir parçanın en fazla bayt uzunluğu; aşırı uzun birleşimler burada kesilir.
pub const MAX_UNIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Space,
    Tab,
    /// Geçersiz UTF-8 baytı.
    Raw(u8),
    /// Kontrol veya görünmez biçim karakteri.
    Control(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    pub len: usize,
    /// Sütun genişliği; sekmede 0 (konuma bağlıdır).
    pub cols: usize,
    pub kind: Kind,
}

impl Unit {
    pub fn cols_at(&self, col: u64, tab: usize) -> u64 {
        match self.kind {
            Kind::Tab => tab as u64 - col % tab as u64,
            _ => self.cols as u64,
        }
    }
}

pub fn decode(b: &[u8]) -> Option<char> {
    let n = match *b.first()? {
        0..=0x7f => return Some(b[0] as char),
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    std::str::from_utf8(b.get(..n)?).ok()?.chars().next()
}

/// Yanındaki basit karakterle asla birleşmeyen yaygın karakterlerin sütun genişliği.
fn simple(c: char) -> Option<usize> {
    match c {
        '\u{a1}'..='\u{ac}'
        | '\u{ae}'..='\u{2ff}'
        | '\u{370}'..='\u{482}'
        | '\u{48a}'..='\u{52f}'
        | '\u{1e00}'..='\u{1eff}'
        | '\u{2010}'..='\u{2027}' => Some(1),
        '\u{3041}'..='\u{3096}'
        | '\u{30a1}'..='\u{30fa}'
        | '\u{3001}'..='\u{3029}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{ff01}'..='\u{ff60}' => Some(2),
        _ => None,
    }
}

fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Yer tutucu yazısı; görünür metin için `None`.
pub fn label(kind: Kind) -> Option<String> {
    const NAMES: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF", "CR", "SO",
        "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS",
        "RS", "US",
    ];
    match kind {
        Kind::Raw(b) => Some(format!("x{b:02X}")),
        Kind::Control('\u{7f}') => Some("DEL".into()),
        Kind::Control(c) => Some(match NAMES.get(c as usize) {
            Some(n) => (*n).into(),
            None => format!("{:04X}", c as u32),
        }),
        _ => None,
    }
}

fn special(kind: Kind, len: usize) -> Unit {
    Unit {
        len,
        cols: label(kind).map_or(1, |l| l.len()),
        kind,
    }
}

fn text(len: usize, cols: usize) -> Unit {
    Unit {
        len,
        cols,
        kind: Kind::Text,
    }
}

/// `b` bir parça sınırında başlamalı ve boş olmamalı. Dönen parça 1. bayttan sonra ASCII içermez;
/// böylece her ASCII baytı kesin bir sınırdır.
pub fn unit_at(b: &[u8]) -> Unit {
    let next_plain = |n: usize| match b.get(n) {
        None => true,
        Some(&x) if x < 0x80 => true,
        Some(_) => decode(&b[n..]).is_none_or(|c| simple(c).is_some()),
    };
    let c0 = b[0];
    match c0 {
        b'\t' => {
            return Unit {
                len: 1,
                cols: 0,
                kind: Kind::Tab,
            };
        }
        0..=0x1f | 0x7f => return special(Kind::Control(c0 as char), 1),
        0x20..=0x7e if next_plain(1) => {
            return Unit {
                len: 1,
                cols: 1,
                kind: if c0 == b' ' { Kind::Space } else { Kind::Text },
            };
        }
        _ => {}
    }
    let Some(c) = decode(b) else {
        return special(Kind::Raw(c0), 1);
    };
    let n = c.len_utf8();
    if hidden(c) || matches!(c, '\u{200c}' | '\u{200d}') {
        return special(Kind::Control(c), n);
    }
    if let Some(w) = simple(c)
        && next_plain(n)
    {
        return text(n, w);
    }
    // Yavaş yol: gerçek grafem bölütleme.
    let mut end = b.len().min(MAX_UNIT);
    if let Some(i) = b[1..end].iter().position(|x| *x < 0x80) {
        end = i + 1;
    }
    let s = match std::str::from_utf8(&b[..end]) {
        Ok(s) => s,
        Err(e) => std::str::from_utf8(&b[..e.valid_up_to()]).unwrap_or_default(),
    };
    let g = s.graphemes(true).next().unwrap_or(&s[..n]);
    text(g.len(), g.width().clamp(1, 2))
}

/// Tüm dilimin parçaları.
pub fn units(b: &[u8]) -> impl Iterator<Item = (usize, Unit)> + '_ {
    let mut i = 0;
    std::iter::from_fn(move || {
        if i >= b.len() {
            return None;
        }
        let u = unit_at(&b[i..]);
        let at = i;
        i += u.len;
        Some((at, u))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting() {
        type Case = (&'static [u8], &'static [(usize, usize)]);
        let cases: &[Case] = &[
            (b"ab", &[(1, 1), (1, 1)]),
            ("şı".as_bytes(), &[(2, 1), (2, 1)]),
            ("e\u{301}x".as_bytes(), &[(3, 1), (1, 1)]),
            ("漢字".as_bytes(), &[(3, 2), (3, 2)]),
            ("👨‍👩‍👧a".as_bytes(), &[(18, 2), (1, 1)]),
            ("🇹🇷🇩🇪".as_bytes(), &[(8, 2), (8, 2)]),
            (b"\xff\xc3a", &[(1, 3), (1, 3), (1, 1)]),
            (b"\0\x1b\x7f", &[(1, 3), (1, 3), (1, 3)]),
            ("a\u{200b}".as_bytes(), &[(1, 1), (3, 4)]),
        ];
        for (b, want) in cases {
            let got: Vec<_> = units(b).map(|(_, u)| (u.len, u.cols)).collect();
            assert_eq!(&got, want, "{b:?}");
        }
    }

    #[test]
    fn fast_path_agrees_with_segmentation() {
        // `simple` aralıkları birbirinin yanında gerçekten bölünmeli ve genişlikleri tutmalı.
        for c in (0xa1..0xffff).filter_map(char::from_u32) {
            if let Some(w) = simple(c) {
                assert_eq!(c.to_string().width(), w, "{:x}", c as u32);
                assert_eq!(
                    format!("a{c}b{c}{c}é漢").graphemes(true).count(),
                    7,
                    "{:x}",
                    c as u32
                );
            }
        }
    }
}
