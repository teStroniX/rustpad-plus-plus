//! Kodlama algılama ve UTF-8'e/UTF-8'den akış halinde dönüştürme.

use crate::file::{Encoding, Eol, FileError};
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{CoderResult, EncoderResult, ISO_2022_JP, UTF_8, UTF_16BE, UTF_16LE};
use std::io::{self, Write};

const MB: usize = 1 << 20;
const WINDOW: usize = 64 * 1024;

/// BOM'un kodlaması ve uzunluğu.
pub(crate) fn bom(data: &[u8]) -> Option<(Encoding, usize)> {
    encoding_rs::Encoding::for_bom(data)
}

/// BOM'suz içeriğin kodlamasını tahmin eder. 1 MB üstünde baştan 1 MB ve dosyaya
/// yayılmış 15 pencere örneklenir; kaçan bozuk bayt UTF-8 sayılsa da kaydederken korunur.
pub(crate) fn detect(data: &[u8], sample_only: bool) -> Encoding {
    let head = &data[..data.len().min(MB)];
    if let Some(e) = detect_utf16(data.len(), &head[..head.len().min(WINDOW)]) {
        return e;
    }
    let windows: Vec<&[u8]> = if !sample_only || data.len() <= 2 * MB {
        vec![data]
    } else {
        let step = (data.len() - WINDOW) / 15;
        let spread = (1..=15).map(|i| i * step).filter(|&s| s >= MB);
        std::iter::once(head)
            .chain(spread.map(|s| &data[s..s + WINDOW]))
            .collect()
    };
    let (mut valid, mut invalid, mut nul) = (0, 0, false);
    for w in &windows {
        let mut w = *w;
        // Pencere bir karakterin ortasında başlamış olabilir.
        if w.as_ptr() != data.as_ptr() {
            let cont = w.iter().take(3).take_while(|&&b| b & 0xC0 == 0x80).count();
            w = &w[cont..];
        }
        let at_end = w.as_ptr_range().end == data.as_ptr_range().end;
        let (v, i) = utf8_stats(w, at_end);
        valid += v;
        invalid += i;
        nul |= memchr::memchr(0, w).is_some();
    }
    // Eski kodlamalarda geçerli çok baytlı UTF-8 dizisi enderdir. NUL içeren ikili
    // dosya da UTF-8 sayılır, çünkü yalnızca bu yol baytları aynen korur.
    if invalid == 0 || valid > invalid || nul {
        return UTF_8;
    }
    // Algılayıcıya ilk ASCII dışı bayttan önceki satır başından itibaren en çok 1 MB verilir.
    let text = windows.iter().find_map(|w| {
        let at = w.iter().position(|b| !b.is_ascii())?;
        let start = memchr::memrchr(b'\n', &w[..at]).map_or(0, |i| i + 1);
        Some(&w[start..w.len().min(start + MB)])
    });
    let mut det = EncodingDetector::new(Iso2022JpDetection::Deny);
    det.feed(text.unwrap_or(head), false);
    det.guess(system_hint(), Utf8Detection::Deny)
}

/// Sistem kod sayfası Türkçe ise 1252/1254 ayrımında ipucu verir.
fn system_hint() -> Option<&'static [u8]> {
    #[cfg(windows)]
    // GÜVENLİK: parametresiz, yan etkisiz sistem çağrısı.
    if unsafe { windows_sys::Win32::Globalization::GetACP() } == 1254 {
        return Some(b"tr");
    }
    None
}

/// (geçerli çok baytlı karakter, bozuk dizi) sayısı.
fn utf8_stats(mut data: &[u8], at_end: bool) -> (usize, usize) {
    let (mut valid, mut invalid) = (0, 0);
    loop {
        let (good, bad) = match std::str::from_utf8(data) {
            Ok(_) => (data.len(), None),
            Err(e) => (e.valid_up_to(), Some(e.error_len())),
        };
        valid += data[..good].iter().filter(|&&b| b >= 0xC0).count();
        match bad {
            None => return (valid, invalid),
            Some(None) => return (valid, invalid + usize::from(at_end)),
            Some(Some(n)) => {
                invalid += 1;
                data = &data[good + n..];
            }
        }
    }
}

/// BOM'suz UTF-16: ASCII ağırlıklı metinde NUL'lar hep aynı yarıdadır.
fn detect_utf16(total: usize, head: &[u8]) -> Option<Encoding> {
    if total < 4 || !total.is_multiple_of(2) {
        return None;
    }
    let (mut even, mut odd) = (0, 0);
    for p in head.as_chunks::<2>().0 {
        even += usize::from(p[0] == 0);
        odd += usize::from(p[1] == 0);
    }
    let pairs = head.len() / 2;
    let (many, few) = (pairs * 2 / 5, pairs / 20);
    match (even, odd) {
        (e, o) if o > many && e <= few => Some(UTF_16LE),
        (e, o) if e > many && o <= few => Some(UTF_16BE),
        _ => None,
    }
}

/// `src`yi UTF-8'e çevirip `sink`e verir. Karşılığı olmayan bayt varsa `true` döner.
/// UTF-16'daki eşsiz vekiller 3 baytlık (WTF-8) biçimde korunur ve aynen geri yazılır.
pub(crate) fn decode(
    src: &[u8],
    enc: Encoding,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    if enc == UTF_16LE || enc == UTF_16BE {
        return decode_utf16(src, enc == UTF_16BE, sink);
    }
    let mut dec = enc.new_decoder_without_bom_handling();
    let mut out = vec![0; src.len().saturating_mul(3).clamp(64, MB)];
    let (mut pos, mut lossy) = (0, false);
    loop {
        let (res, read, written, errors) = dec.decode_to_utf8(&src[pos..], &mut out, true);
        pos += read;
        lossy |= errors;
        sink(&out[..written])?;
        if res == CoderResult::InputEmpty {
            return Ok(lossy);
        }
    }
}

fn decode_utf16(src: &[u8], big: bool, sink: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<bool> {
    // Yarım kalan son bayt metin değildir; U+FFFD olur.
    let (units, tail) = src.as_chunks::<2>();
    let odd = !tail.is_empty();
    let units = units.iter().map(|&p| {
        if big {
            u16::from_be_bytes(p)
        } else {
            u16::from_le_bytes(p)
        }
    });
    let mut out: Vec<u8> = Vec::with_capacity(src.len().min(MB) + 4);
    for c in char::decode_utf16(units) {
        match c {
            Ok(c) if c.is_ascii() => out.push(c as u8),
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(e) => {
                let u = e.unpaired_surrogate();
                out.extend_from_slice(&[
                    0xE0 | (u >> 12) as u8,
                    0x80 | (u >> 6 & 0x3F) as u8,
                    0x80 | (u & 0x3F) as u8,
                ]);
            }
        }
        if out.len() >= MB {
            sink(&out)?;
            out.clear();
        }
    }
    if odd {
        out.extend_from_slice("\u{FFFD}".as_bytes());
    }
    sink(&out)?;
    Ok(odd)
}

/// Satır sonu istatistiği: ilk 1 MB sayılır, sonrasında yalnızca varlık aranır.
#[derive(Default)]
pub(crate) struct EolScan {
    crlf: usize,
    lf: usize,
    has_cr: bool,
    seen: usize,
    prev_cr: bool,
}

impl EolScan {
    pub fn feed(&mut self, data: &[u8]) {
        if self.seen < MB {
            for i in memchr::memchr_iter(b'\n', data) {
                let cr = if i == 0 {
                    self.prev_cr
                } else {
                    data[i - 1] == b'\r'
                };
                if cr {
                    self.crlf += 1;
                } else {
                    self.lf += 1;
                }
            }
        } else if self.crlf + self.lf == 0 && memchr::memchr(b'\n', data).is_some() {
            self.lf = 1;
        }
        if !self.has_cr {
            self.has_cr = memchr::memchr(b'\r', data).is_some();
        }
        self.prev_cr = data.last().map_or(self.prev_cr, |&b| b == b'\r');
        self.seen += data.len();
    }
    /// Baskın satır sonu; `Cr` yalnızca hiç `\n` yoksa döner.
    pub fn eol(&self) -> Option<Eol> {
        match (self.crlf, self.lf) {
            (0, 0) => self.has_cr.then_some(Eol::Cr),
            (c, l) if c >= l => Some(Eol::CrLf),
            _ => Some(Eol::Lf),
        }
    }
}

/// UTF-8 içeriği hedef kodlamada `w`ye yazan akış.
pub(crate) struct Writer<W: Write> {
    w: W,
    encoding: Encoding,
    /// `\n` ve `\r\n`, `\r` olarak yazılır.
    cr: bool,
    enc: Option<encoding_rs::Encoder>,
    out: Vec<u8>,
}

impl<W: Write> Writer<W> {
    pub fn new(mut w: W, encoding: Encoding, bom: bool, cr: bool) -> io::Result<Self> {
        let utf16 = encoding == UTF_16LE || encoding == UTF_16BE;
        if bom {
            if encoding == UTF_8 {
                w.write_all(b"\xEF\xBB\xBF")?;
            } else if encoding == UTF_16LE {
                w.write_all(b"\xFF\xFE")?;
            } else if encoding == UTF_16BE {
                w.write_all(b"\xFE\xFF")?;
            }
        }
        Ok(Self {
            w,
            encoding,
            cr,
            enc: (!utf16 && encoding != UTF_8).then(|| encoding.new_encoder()),
            out: Vec::new(),
        })
    }
    /// Baytlar hiç dokunulmadan yazılabilir mi?
    pub fn is_raw(&self) -> bool {
        self.encoding == UTF_8 && !self.cr
    }
    pub fn raw(&mut self, data: &[u8]) -> io::Result<()> {
        self.w.write_all(data)
    }
    /// `data`nın yazılan bölümünün uzunluğunu verir; kalan, sonraki pencerenin başına
    /// eklenmelidir. `base`: `data`nın belgedeki ofseti. `last` ise tümü yazılır.
    pub fn window(&mut self, data: &[u8], base: usize, last: bool) -> Result<usize, FileError> {
        let mut data = data;
        if self.cr && !last && data.last() == Some(&b'\r') {
            data = &data[..data.len() - 1];
        }
        if !self.cr {
            return self.text(data, base, last);
        }
        let mut pos = 0;
        for nl in memchr::memchr_iter(b'\n', data) {
            let end = nl - usize::from(nl > pos && data[nl - 1] == b'\r');
            self.text(&data[pos..end], base + pos, true)?;
            self.text(b"\r", base + end, true)?;
            pos = nl + 1;
        }
        Ok(pos + self.text(&data[pos..], base + pos, last)?)
    }
    /// Durumlu kodlamaları (ISO-2022-JP) kapatır ve tamponu boşaltır.
    pub fn finish(mut self) -> io::Result<W> {
        if let Some(enc) = &mut self.enc {
            let mut out = [0; 64];
            let (_, _, n) = enc.encode_from_utf8_without_replacement("", &mut out, true);
            self.w.write_all(&out[..n])?;
        }
        self.w.flush()?;
        Ok(self.w)
    }
    fn unencodable(&self, offset: usize) -> FileError {
        FileError::Unencodable {
            encoding: self.encoding.name(),
            offset,
        }
    }
    fn text(&mut self, data: &[u8], base: usize, last: bool) -> Result<usize, FileError> {
        if self.encoding == UTF_8 {
            self.w.write_all(data)?;
            return Ok(data.len());
        }
        let mut pos = 0;
        while pos < data.len() {
            let rest = &data[pos..];
            let (valid, error) = match std::str::from_utf8(rest) {
                Ok(s) => (s, None),
                Err(e) => {
                    let (good, bad) = rest.split_at(e.valid_up_to());
                    let good = std::str::from_utf8(good).expect("geçerliliği denetlendi");
                    (good, Some((e.error_len(), bad)))
                }
            };
            self.valid(valid, base + pos)?;
            pos += valid.len();
            match error {
                None => {}
                Some((None, _)) if !last => return Ok(pos),
                Some((_, bad)) => {
                    // Yarım vekil dizisi pencere sonunda kalmış olabilir.
                    if self.enc.is_none() && bad[0] == 0xED && bad.len() < 3 && !last {
                        return Ok(pos);
                    }
                    match (&self.enc, bad) {
                        (None, &[0xED, b @ 0xA0..=0xBF, c @ 0x80..=0xBF, ..]) => {
                            let u = 0xD000 | u16::from(b & 0x3F) << 6 | u16::from(c & 0x3F);
                            let bytes = self.unit(u);
                            self.w.write_all(&bytes)?;
                            pos += 3;
                        }
                        _ => return Err(self.unencodable(base + pos)),
                    }
                }
            }
        }
        Ok(pos)
    }
    fn unit(&self, u: u16) -> [u8; 2] {
        if self.encoding == UTF_16BE {
            u.to_be_bytes()
        } else {
            u.to_le_bytes()
        }
    }
    fn valid(&mut self, mut s: &str, mut base: usize) -> Result<(), FileError> {
        if s.is_empty() {
            return Ok(());
        }
        let Some(enc) = &mut self.enc else {
            let mut out = std::mem::take(&mut self.out);
            out.clear();
            s.encode_utf16()
                .for_each(|u| out.extend_from_slice(&self.unit(u)));
            self.w.write_all(&out)?;
            self.out = out;
            return Ok(());
        };
        self.out.resize(WINDOW, 0);
        loop {
            let (res, read, written) = enc.encode_from_utf8_without_replacement(s, &mut self.out, false);
            self.w.write_all(&self.out[..written])?;
            s = &s[read..];
            base += read;
            match res {
                EncoderResult::InputEmpty => return Ok(()),
                EncoderResult::OutputFull => {}
                EncoderResult::Unmappable(c) => {
                    return Err(self.unencodable(base - c.len_utf8()));
                }
            }
        }
    }
}

/// Çevrilen metnin kaynağın baytlarını aynen geri verip vermediğini akış halinde denetler.
///
/// UTF-8 ve UTF-16 (çözme hatası yoksa) ile tek baytlı kodlamalar birebirdir, denetlenmez.
pub(crate) enum Verifier<'a> {
    Exact,
    /// Durumsuz çok baytlı kodlama. Her karakterin karşılığı bir kez hesaplanır, çünkü
    /// `encoding_rs` Çince/Japonca kodlamada tabloyu doğrusal arar.
    Table {
        encoding: Encoding,
        rest: &'a [u8],
        ok: bool,
        /// BMP karakteri -> kodlanmış baytlar (0: hesaplanmadı).
        cache: Vec<u32>,
    },
    /// Durumlu kodlama (ISO-2022-JP): gerçek yazıcıyla.
    Stream(Box<Writer<Matches<'a>>>, bool),
}

/// Yazılanı beklenen baytlarla karşılaştırır.
pub(crate) struct Matches<'a> {
    rest: &'a [u8],
    ok: bool,
}

impl Write for Matches<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.rest.strip_prefix(buf) {
            Some(rest) => self.rest = rest,
            None => self.ok = false,
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Kodlanamayan karakter. Gerçek bir dizi değildir.
const UNMAPPED: u32 = u32::MAX;

/// Karakterin baytları, ilk bayt en altta. Çok baytlı dizide 0 bulunmadığından uzunluk
/// değerden anlaşılır.
fn encode_char(encoding: Encoding, c: char) -> u32 {
    let mut out = [0; 16];
    let mut enc = encoding.new_encoder();
    match enc.encode_from_utf8_without_replacement(c.encode_utf8(&mut [0; 4]), &mut out, true) {
        (EncoderResult::InputEmpty, _, 1..=4) => u32::from_le_bytes([out[0], out[1], out[2], out[3]]),
        _ => UNMAPPED,
    }
}

impl<'a> Verifier<'a> {
    pub fn new(src: &'a [u8], encoding: Encoding) -> Self {
        let utf = [UTF_8, UTF_16LE, UTF_16BE].contains(&encoding);
        if utf || encoding.is_single_byte() {
            return Self::Exact;
        }
        if encoding == ISO_2022_JP {
            let m = Matches { rest: src, ok: true };
            if let Ok(w) = Writer::new(m, encoding, false, false) {
                return Self::Stream(Box::new(w), true);
            }
        }
        Self::Table {
            encoding,
            rest: src,
            ok: true,
            cache: vec![0; 0x1_0000],
        }
    }
    /// `text`: çözücünün verdiği, karakter sınırında biten parça.
    pub fn feed(&mut self, text: &[u8]) {
        match self {
            Self::Exact => {}
            Self::Stream(w, ok) => *ok = *ok && w.window(text, 0, true).is_ok(),
            Self::Table {
                encoding,
                rest,
                ok,
                cache,
            } => {
                if *ok {
                    match match_table(encoding, rest, cache, text) {
                        Some(r) => *rest = r,
                        None => *ok = false,
                    }
                }
            }
        }
    }
    /// Tüm kaynak aynen üretildi mi?
    pub fn finish(self) -> bool {
        match self {
            Self::Exact => true,
            Self::Stream(w, ok) => ok && w.finish().is_ok_and(|m| m.ok && m.rest.is_empty()),
            Self::Table { rest, ok, .. } => ok && rest.is_empty(),
        }
    }
}

/// `text`in karşılığı `rest`in başındaysa kalanı verir.
fn match_table<'a>(
    encoding: Encoding,
    mut rest: &'a [u8],
    cache: &mut [u32],
    text: &[u8],
) -> Option<&'a [u8]> {
    let mut text = std::str::from_utf8(text).ok()?;
    while !text.is_empty() {
        let n = encoding_rs::Encoding::ascii_valid_up_to(text.as_bytes());
        rest = rest.strip_prefix(&text.as_bytes()[..n])?;
        text = &text[n..];
        for c in text.chars().take_while(|c| !c.is_ascii()) {
            let code = match cache.get_mut(c as usize) {
                Some(slot) => {
                    if *slot == 0 {
                        *slot = encode_char(encoding, c);
                    }
                    *slot
                }
                None => encode_char(encoding, c),
            };
            if code == UNMAPPED {
                return None;
            }
            let len = 4 - code.leading_zeros() as usize / 8;
            rest = rest.strip_prefix(&code.to_le_bytes()[..len])?;
            text = &text[c.len_utf8()..];
        }
    }
    Some(rest)
}
