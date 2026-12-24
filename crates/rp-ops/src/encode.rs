//! Seçili metni başka gösterime çevirir: Base64, URL, Unix zamanı, SHA-256, GUID.
//!
//! Her seçim ayrı çevrilir; biri çevrilemezse hiçbiri değişmez. Çözme ve zaman işlemlerinde
//! seçimin başındaki ve sonundaki boşluklar yerinde kalır.
use crate::lines::Outcome;
use crate::{Op, OpError};
use base64::Engine;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose::STANDARD};
use rp_text::{Edit, Selection, Snapshot};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::ops::Range;

pub(crate) fn convert(s: &Snapshot, sels: &[Selection], op: Op) -> Result<Outcome, OpError> {
    let ranges = if op == Op::NewGuid {
        carets(sels)
    } else {
        crate::case::selected(sels)
    };
    if ranges.is_empty() {
        return Err(OpError::NoSelection);
    }
    let (mut edits, mut after) = (vec![], vec![]);
    let (mut added, mut removed) = (0, 0);
    for mut range in ranges {
        let mut old = s.read(range.clone());
        if matches!(op, Op::Base64Decode | Op::TimeToDate | Op::DateToTime) {
            let start = old.len() - old.trim_ascii_start().len();
            old = old.trim_ascii().to_vec();
            range = range.start + start..range.start + start + old.len();
        }
        let new = match op {
            Op::NewGuid => guid(random()?).into_bytes(),
            Op::Base64Encode => STANDARD.encode(&old).into_bytes(),
            Op::Base64Decode => text(base64_decode(&old).ok_or(OpError::NotBase64)?)?,
            Op::UrlEncode => url_encode(&old).into_bytes(),
            Op::UrlDecode => text(url_decode(&old))?,
            Op::TimeToDate => time_to_date(&old).ok_or(OpError::NotTime)?.into_bytes(),
            Op::DateToTime => date_to_time(&old).ok_or(OpError::NotDate)?.into_bytes(),
            _ => sha256(&old).into_bytes(),
        };
        let start = range.start + added - removed;
        let end = start + new.len();
        after.push(Selection {
            anchor: if op == Op::NewGuid { end } else { start },
            head: end,
        });
        added += new.len();
        removed += range.len();
        if new != old {
            edits.push(Edit { range, insert: new });
        }
    }
    Ok((edits, after))
}

/// Seçimler ve imleçler; sıralı, çakışmasız.
fn carets(sels: &[Selection]) -> Vec<Range<usize>> {
    let mut v: Vec<_> = sels.iter().map(Selection::range).collect();
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = vec![];
    for r in v {
        match out.last_mut() {
            Some(p) if r.start <= p.end => p.end = p.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Belgeye yalnızca metin yazılır.
fn text(bytes: Vec<u8>) -> Result<Vec<u8>, OpError> {
    match std::str::from_utf8(&bytes) {
        Ok(t) if !t.contains('\0') => Ok(bytes),
        _ => Err(OpError::NotText),
    }
}

/// Olağan ve URL'ye uygun alfabeyi, dolgulu ya da dolgusuz çözer; satırlara bölünmüş olabilir.
pub fn base64_decode(data: &[u8]) -> Option<Vec<u8>> {
    const ANY: GeneralPurpose = GeneralPurpose::new(
        &URL_SAFE,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let data: Vec<u8> = data
        .iter()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'+' => b'-',
            b'/' => b'_',
            b => *b,
        })
        .collect();
    ANY.decode(data).ok()
}

fn url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len());
    for &b in data {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b.into());
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Ardından iki onaltılık basamak gelmeyen `%` ve `+` olduğu gibi kalır.
fn url_decode(data: &[u8]) -> Vec<u8> {
    let digit = |i: usize| char::from(*data.get(i)?).to_digit(16);
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        match (data[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

fn sha256(data: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(data) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn random() -> Result<[u8; 16], OpError> {
    let mut b = [0; 16];
    getrandom::fill(&mut b).map_err(|_| OpError::NoRandom)?;
    Ok(b)
}

/// Rastgele GUID (sürüm 4).
fn guid(mut b: [u8; 16]) -> String {
    b[6] = b[6] & 0x0F | 0x40;
    b[8] = b[8] & 0x3F | 0x80;
    let mut out = String::with_capacity(36);
    for (i, b) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn base64_encode(data: &[u8]) -> String {
    STANDARD.encode(data)
}

/// Yeni rastgele GUID; sistem rastgele sayı veremezse `None`.
pub fn new_guid() -> Option<String> {
    random().ok().map(guid)
}

const DAY: i64 = 86_400;

/// Unix saniyesinin UTC tarihi; 0000-9999 yılları dışında `None`.
pub fn utc_date(seconds: i64) -> Option<String> {
    let (days, rest) = (seconds.div_euclid(DAY), seconds.rem_euclid(DAY));
    // Yıl 1 Mart'ta başlar; artık gün yılın sonuna gelir.
    let z = days.checked_add(719_468)?;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    if !(0..=9999).contains(&year) {
        return None;
    }
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    Some(format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z"))
}

fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Birim büyüklükten anlaşılır: saniye, milisaniye, mikrosaniye ya da nanosaniye.
fn time_to_date(data: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(data).ok()?;
    if !t.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let n: i64 = t.parse().ok()?;
    let (unit, digits) = match n.unsigned_abs() {
        0..100_000_000_000 => (1, 0),
        100_000_000_000..100_000_000_000_000 => (1000, 3),
        100_000_000_000_000..100_000_000_000_000_000 => (1_000_000, 6),
        _ => (1_000_000_000, 9),
    };
    let mut date = utc_date(n.div_euclid(unit))?;
    let part = n.rem_euclid(unit);
    if part != 0 {
        date.pop();
        let _ = write!(date, ".{part:0digits$}Z");
    }
    Some(date)
}

/// `2026-12-24`, `2026-12-24 14:51`, `2026-12-24T14:51:59.123+03:00`. Dilimi yazılmamış saat UTC
/// sayılır. Kesirli saniye milisaniye, ötekiler saniye verir.
fn date_to_time(data: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(data).ok()?;
    let num = |t: &str, len: usize, max: i64| {
        let ok = t.len() == len && t.bytes().all(|b| b.is_ascii_digit());
        ok.then(|| t.parse().ok()).flatten().filter(|n| *n <= max)
    };
    let (date, time) = match t.find(['T', 't', ' ']) {
        Some(i) => (&t[..i], Some(t[i + 1..].trim())),
        None => (t, None),
    };
    let mut parts = date.split('-');
    let year = num(parts.next()?, 4, 9999)?;
    let month = num(parts.next()?, 2, 12)?;
    let day = num(parts.next()?, 2, 31)?;
    if parts.next().is_some() {
        return None;
    }
    let mut seconds = days(year, month, day) * DAY;
    // Olmayan gün (30 Şubat, 0. ay) geri çevrilince başka gün çıkar.
    if utc_date(seconds)?.get(..10) != Some(date) {
        return None;
    }
    let Some(time) = time else {
        return Some(seconds.to_string());
    };
    let (clock, offset) = match time.find(['Z', 'z', '+', '-']) {
        Some(i) => time.split_at(i),
        None => (time, "Z"),
    };
    if !matches!(offset, "Z" | "z") {
        let digits = offset[1..].replacen(':', "", 1);
        let (h, m) = (num(digits.get(..2)?, 2, 14)?, digits.get(2..)?);
        let m = if m.is_empty() { 0 } else { num(m, 2, 59)? };
        let shift = h * 3600 + m * 60;
        seconds -= if offset.starts_with('-') { -shift } else { shift };
    }
    let mut parts = clock.trim_end().split(':');
    seconds += num(parts.next()?, 2, 23)? * 3600 + num(parts.next()?, 2, 59)? * 60;
    let mut millis = None;
    if let Some(s) = parts.next() {
        let (s, fraction) = s.split_once('.').map_or((s, None), |(s, f)| (s, Some(f)));
        seconds += num(s, 2, 59)?;
        if let Some(f) = fraction {
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            millis = Some(format!("{f:0<3}")[..3].parse::<i64>().ok()?);
        }
    }
    if parts.next().is_some() {
        return None;
    }
    Some(match millis {
        Some(ms) => (seconds * 1000 + ms).to_string(),
        None => seconds.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip_across_the_calendar() {
        for day in (days(0, 1, 1)..=days(9999, 12, 31)).step_by(13) {
            let t = day * DAY + day.rem_euclid(DAY);
            let date = utc_date(t).unwrap();
            assert_eq!(date_to_time(date.as_bytes()), Some(t.to_string()), "{date}");
        }
        assert_eq!(utc_date(days(9999, 12, 31) * DAY + DAY), None);
        assert_eq!(utc_date(i64::MAX), None);
        assert_eq!(utc_date(i64::MIN), None);
    }

    #[test]
    fn guid_is_version_4() {
        assert_eq!(guid([0xFF; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(guid([0; 16]), "00000000-0000-4000-8000-000000000000");
        assert_ne!(random().unwrap(), random().unwrap());
    }
}
