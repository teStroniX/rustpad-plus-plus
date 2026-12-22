//! Türk alfabesine göre sıralama anahtarı. Anahtarlar bayt bayt karşılaştırılır.
//!
//! Önce harf büyüklüğü yok sayılır (`I`=`ı`, `İ`=`i`); eşitlikte ham bayt sırası belirler,
//! bu yüzden sıra tamdır ve yalnız birebir aynı satırlar eşittir. Şapkalı `â`, `î`, `û`
//! kendi harfiyle aynı yerdedir. Diğer karakterler kod noktası sırasıyla z'den, geçersiz UTF-8
//! baytları da onlardan sonra gelir.
use std::ops::Range;

/// ASCII ve Türkçe harfler tek bayttır; kalanlar bu değerden başlayan üç bayttır.
const WIDE: u8 = 0xA0;
const INVALID: u32 = 0x11_0000;

/// ASCII tablosu ve sırayla ç, ğ, ı, ö, ş, ü.
const CODES: ([u8; 128], [u8; 6]) = codes();
const ASCII: [u8; 128] = CODES.0;
const EXTRA: [u8; 6] = CODES.1;

const fn codes() -> ([u8; 128], [u8; 6]) {
    let (mut ascii, mut extra) = ([0; 128], [0; 6]);
    let (mut c, mut code, mut e) = (0u8, 0u8, 0);
    while c < 128 {
        if c == b'i' {
            extra[e] = code;
            e += 1;
            code += 1;
        }
        if !c.is_ascii_uppercase() {
            ascii[c as usize] = code;
            code += 1;
        }
        if c.is_ascii_lowercase() {
            ascii[c.to_ascii_uppercase() as usize] = ascii[c as usize];
        }
        if matches!(c, b'c' | b'g' | b'o' | b's' | b'u') {
            extra[e] = code;
            e += 1;
            code += 1;
        }
        c += 1;
    }
    assert!(code < WIDE);
    ascii[b'I' as usize] = extra[2];
    (ascii, extra)
}

fn push_wide(v: u32, out: &mut Vec<u8>) {
    out.extend_from_slice(&[WIDE + (v >> 16) as u8, (v >> 8) as u8, v as u8]);
}

fn push_char(c: char, out: &mut Vec<u8>) {
    let code = match c {
        c if c.is_ascii() => ASCII[c as usize],
        'ç' | 'Ç' => EXTRA[0],
        'ğ' | 'Ğ' => EXTRA[1],
        'ı' => EXTRA[2],
        'ö' | 'Ö' => EXTRA[3],
        'ş' | 'Ş' => EXTRA[4],
        'ü' | 'Ü' => EXTRA[5],
        'İ' | 'î' | 'Î' => ASCII[b'i' as usize],
        'â' | 'Â' => ASCII[b'a' as usize],
        'û' | 'Û' => ASCII[b'u' as usize],
        _ => {
            let mut low = c.to_lowercase();
            let folded = match (low.next(), low.next()) {
                (Some(l), None) => l,
                _ => c,
            };
            return push_wide(folded as u32, out);
        }
    };
    out.push(code);
}

/// `natural` ise rakam dizisi, baştaki sıfırlar atılıp uzunluğu öne yazılarak sayı gibi sıralanır.
fn push_key(line: &[u8], natural: bool, out: &mut Vec<u8>) {
    for part in line.utf8_chunks() {
        let mut rest = part.valid();
        while let Some(c) = rest.chars().next() {
            if natural && c.is_ascii_digit() {
                let end = rest.bytes().take_while(u8::is_ascii_digit).count();
                let digits = rest[..end].trim_start_matches('0').as_bytes();
                out.push(ASCII[b'0' as usize]);
                out.resize(out.len() + digits.len() / 255, 255);
                out.push((digits.len() % 255) as u8);
                out.extend_from_slice(digits);
                rest = &rest[end..];
            } else {
                push_char(c, out);
                rest = &rest[c.len_utf8()..];
            }
        }
        for &b in part.invalid() {
            push_wide(INVALID + u32::from(b), out);
        }
    }
}

/// Satırların artan sırası: `sonuç[yeni] = eski`.
pub(crate) fn sorted(data: &[u8], lines: &[Range<usize>], natural: bool) -> Vec<usize> {
    struct Item {
        /// Anahtarın ilk 8 baytı; çoğu karşılaştırma burada biter.
        prefix: u64,
        key: Range<usize>,
        line: usize,
    }
    let mut keys = Vec::with_capacity(data.len());
    let mut items: Vec<Item> = lines
        .iter()
        .enumerate()
        .map(|(line, r)| {
            let start = keys.len();
            push_key(&data[r.clone()], natural, &mut keys);
            let mut prefix = [0; 8];
            let n = (keys.len() - start).min(8);
            prefix[..n].copy_from_slice(&keys[start..start + n]);
            Item {
                prefix: u64::from_be_bytes(prefix),
                key: start..keys.len(),
                line,
            }
        })
        .collect();
    items.sort_by(|a, b| {
        a.prefix
            .cmp(&b.prefix)
            .then_with(|| keys[a.key.clone()].cmp(&keys[b.key.clone()]))
            .then_with(|| data[lines[a.line].clone()].cmp(&data[lines[b.line].clone()]))
    });
    items.into_iter().map(|i| i.line).collect()
}

#[cfg(test)]
pub(crate) fn compare(a: &[u8], b: &[u8], natural: bool) -> std::cmp::Ordering {
    let key = |x: &[u8]| {
        let mut k = vec![];
        push_key(x, natural, &mut k);
        k
    };
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}
