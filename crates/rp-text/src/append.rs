//! Büyüyen dosyanın (ör. günlük) yeni bölümünü okuma.
use crate::{Eol, FileError, FileFormat, FileStamp, Snapshot};
use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Dosyaya eklenen metin ve onunla birlikte yeni damga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Appended {
    pub text: Vec<u8>,
    pub stamp: FileStamp,
}

/// Bir seferde en çok bu kadar okunur; kalanı sonraki çağrıya kalır.
const MAX: u64 = 64 << 20;
/// Eski içeriğin yerinde durduğu başta ve sonda bu kadar baytla sınanır.
const PROBE: u64 = 256;

/// `old` damgalı içeriğin (`s`) ardına eklenenler. Dosya yalnızca büyümediyse (kısaldı, yerine
/// yenisi geldi) veya kodlaması parça parça çevrilemiyorsa `None`; dosya baştan açılmalıdır.
pub fn read_appended(
    path: &Path,
    s: &Snapshot,
    format: &FileFormat,
    old: FileStamp,
) -> Result<Option<Appended>, FileError> {
    let wide = format.encoding == UTF_16LE || format.encoding == UTF_16BE;
    let simple = format.encoding == UTF_8 || wide || format.encoding.is_single_byte();
    // Boş dosyanın kodlaması ve satır sonu ilk satırıyla belli olur.
    if !simple || format.eol == Eol::Cr || s.is_empty() || !s.index_ready() {
        return Ok(None);
    }
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if meta.len() < old.len {
        return Ok(None);
    }
    let bom = match (format.bom, wide) {
        (false, _) => 0,
        (true, true) => 2,
        (true, false) => 3,
    };
    let probe = PROBE.min(old.len - old.len.min(bom)) & !1;
    let mut read = |at: u64, len: u64| {
        let mut v = vec![];
        file.seek(SeekFrom::Start(at))?;
        (&mut file).take(len).read_to_end(&mut v).map(|_| v)
    };
    let head = decode(format, read(bom, probe)?).0;
    let tail = decode(format, read(old.len - probe, probe)?).0;
    let n = s.len();
    // Aralığın ucuna denk gelen bölünmüş karakter karşılaştırmaya girmez.
    let same = |text: &[u8], ours: &[u8]| {
        let cut = |b: &[u8]| b[3.min(b.len())..b.len().saturating_sub(3).max(3.min(b.len()))].to_vec();
        cut(text) == cut(ours)
    };
    if head.len() > n
        || tail.len() > n
        || !same(&head, &s.read(0..head.len()))
        || !same(&tail, &s.read(n - tail.len()..n))
    {
        return Ok(None);
    }
    let raw = read(old.len, MAX)?;
    let (text, used) = decode(format, raw);
    let stamp = FileStamp {
        len: old.len + used as u64,
        modified: meta.modified().ok(),
    };
    Ok(Some(Appended { text, stamp }))
}

/// Bellekteki biçime çevirir; ikinci değer kullanılan bayt sayısıdır. UTF-16'da yarım kalan
/// karakter sonraki okumaya bırakılır.
fn decode(format: &FileFormat, mut raw: Vec<u8>) -> (Vec<u8>, usize) {
    if format.encoding == UTF_8 {
        let n = raw.len();
        return (raw, n);
    }
    if !format.encoding.is_single_byte() {
        raw.truncate(raw.len() & !1);
        let high = if format.encoding == UTF_16LE { 1 } else { 2 };
        if raw.len() >= 2 && (0xD8..0xDC).contains(&raw[raw.len() - high]) {
            raw.truncate(raw.len() - 2);
        }
    }
    let text = format.encoding.decode_without_bom_handling(&raw).0;
    (text.into_owned().into_bytes(), raw.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open;
    use std::io::Write;

    fn grow(first: &[u8], more: &[u8]) -> Option<(String, usize)> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.log");
        std::fs::write(&p, first).unwrap();
        let mut f = open(&p, None).unwrap();
        let old = f.stamp;
        File::options()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(more)
            .unwrap();
        let a = read_appended(&p, &f.buffer.snapshot(), &f.format, old).unwrap()?;
        let used = (a.stamp.len - old.len) as usize;
        f.buffer.append(a.text).unwrap();
        assert!(!f.buffer.is_dirty() && !f.buffer.can_undo());
        let s = f.buffer.snapshot();
        Some((String::from_utf8(s.read(0..s.len())).unwrap(), used))
    }
    fn wide(t: &str) -> Vec<u8> {
        t.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn grown_part_joins_the_text() {
        let (t, _) = grow("bir\r\n".as_bytes(), "iki ğ\r\n".as_bytes()).unwrap();
        assert_eq!(t, "bir\r\niki ğ\r\n");
        let long = "satır ğüş\n".repeat(200);
        assert_eq!(grow(long.as_bytes(), b"x").unwrap().0, long.clone() + "x");
        let bom = ["\u{feff}".as_bytes(), long.as_bytes()].concat();
        assert_eq!(grow(&bom, b"x").unwrap().0, long + "x");
    }

    #[test]
    fn other_encodings_are_converted() {
        let e = |t: &str| encoding_rs::WINDOWS_1254.encode(t).0.into_owned();
        let old = "işlem başladı, ığdır şöyle\r\n".repeat(20);
        let (t, _) = grow(&e(&old), &e("çıktı ş\r\n")).unwrap();
        assert_eq!(t, old.clone() + "çıktı ş\r\n");
        // Yarım kalan karakter sonraki okumaya kalır.
        let mut more = wide("ş😀");
        more.truncate(5);
        let first = [&[0xff, 0xfe][..], &wide(&old)].concat();
        assert_eq!(grow(&first, &more).unwrap(), (old + "ş", 2));
    }

    #[test]
    fn replaced_files_are_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.log");
        let check = |first: &str, now: &str| {
            std::fs::write(&p, first).unwrap();
            let f = open(&p, None).unwrap();
            std::fs::write(&p, now).unwrap();
            read_appended(&p, &f.buffer.snapshot(), &f.format, f.stamp).unwrap()
        };
        assert!(check("birinci dosya\n", "x\n").is_none());
        assert!(check("birinci dosya\n", "ikinci dosya, daha uzun\n").is_none());
        assert!(check("", "a\n").is_none());
        assert!(check("birinci dosya\n", "birinci dosya\nek").is_some());
    }
}
