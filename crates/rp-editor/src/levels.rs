//! Günlük satırlarının düzeyi.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

/// Düzey satırın başlarında aranır.
pub const HEAD: usize = 256;

/// Satırdaki ilk düzey sözcüğü. Küçük harfli olan ancak düzey yazıldığı belliyse sayılır:
/// `level=error`, `"warn"`, `[debug]` ya da satır başında `fail:`.
pub fn level(line: &[u8]) -> Option<Level> {
    let line = &line[..line.len().min(HEAD)];
    let mut at = 0;
    while at < line.len() {
        if !line[at].is_ascii_alphabetic() {
            at += 1;
            continue;
        }
        let rest = &line[at..];
        let n = rest
            .iter()
            .position(|b| !b.is_ascii_alphanumeric() && *b != b'_' && *b < 0x80)
            .unwrap_or(rest.len());
        let word = &rest[..n];
        let upper = word.iter().all(u8::is_ascii_uppercase);
        let before = at.checked_sub(1).map(|i| line[i]);
        let marked = match before {
            Some(b) => b"[=\"<|(".contains(&b),
            None => rest.get(n) == Some(&b':'),
        };
        // Sözcük bir sayıya yapışıksa (`0xERROR`) düzey değildir.
        let whole = before.is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_');
        if (upper || marked)
            && whole
            && let Some(l) = named(word)
        {
            return Some(l);
        }
        at += n;
    }
    None
}

fn named(word: &[u8]) -> Option<Level> {
    let mut up = [0; 11];
    let w = up.get_mut(..word.len())?;
    w.copy_from_slice(word);
    w.make_ascii_uppercase();
    Some(match &*w {
        b"ERROR" | b"ERR" | b"FATAL" | b"FTL" | b"CRITICAL" | b"CRIT" | b"SEVERE" | b"PANIC" | b"FAIL"
        | b"ALERT" | b"EMERG" | b"HATA" => Level::Error,
        b"WARN" | b"WARNING" | b"WRN" | b"UYARI" => Level::Warn,
        b"INFO" | b"INF" | b"INFORMATION" | b"NOTICE" => Level::Info,
        b"DEBUG" | b"DBG" | b"DBUG" | b"TRACE" | b"TRC" | b"TRCE" | b"VERBOSE" | b"VRB" | b"FINE" => {
            Level::Debug
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_level_word_decides() {
        use Level::*;
        for (line, want) in [
            ("2024-05-01 12:00:01 ERROR db: no connection", Some(Error)),
            ("2024-05-01T12:00:01Z [WRN] disk almost full", Some(Warn)),
            ("12:00 INFO retry after ERROR", Some(Info)),
            ("ts=1 level=error msg=\"x\"", Some(Error)),
            ("{\"level\":\"warning\",\"msg\":\"error\"}", Some(Warn)),
            ("fail: Microsoft.Hosting[0]", Some(Error)),
            ("[debug] cache", Some(Debug)),
            ("there was an error in the request", None),
            ("TERROR MYERROR_X ERROR2", None),
            ("ığ ERROR", Some(Error)),
            ("", None),
        ] {
            assert_eq!(level(line.as_bytes()), want, "{line}");
        }
    }
}
