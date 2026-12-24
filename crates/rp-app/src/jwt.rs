//! JWT içeriğini okur. İmzayı doğrulamaz; belirteç bilgisayardan çıkmaz.
use crate::app::{App, memory_eol};
use crate::i18n::{T, fill};
use rp_text::{Edit, Eol, Selection};
use serde_json::{Map, Value};
use std::time::UNIX_EPOCH;

/// İmlecin iki yanında aranacak en uzun belirteç.
const REACH: usize = 64 * 1024;

struct Token {
    json: String,
    /// `exp` alanı, Unix saniyesi.
    expires: Option<i64>,
}

fn read(text: &str) -> Option<Token> {
    let text = text.trim();
    let text = match text.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("bearer ") => &text[7..],
        _ => text,
    };
    let parts: Vec<_> = text.trim().split('.').collect();
    let [header, payload, _signature] = parts[..] else {
        return None;
    };
    let part = |t: &str| -> Option<Map<String, Value>> {
        serde_json::from_slice(&rp_ops::base64_decode(t.as_bytes())?).ok()
    };
    let (header, payload) = (part(header)?, part(payload)?);
    let expires = payload.get("exp").and_then(Value::as_f64).map(|n| n as i64);
    let all = Map::from_iter([
        ("header".to_owned(), Value::Object(header)),
        ("payload".to_owned(), Value::Object(payload)),
    ]);
    Some(Token {
        json: serde_json::to_string_pretty(&all).ok()? + "\n",
        expires,
    })
}

fn in_token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-_.=".contains(&b)
}

impl App {
    /// Seçili metin, yoksa imlecin üzerindeki belirteç.
    fn token_text(&self) -> Option<String> {
        let (tab, doc) = self.ws.active()?;
        let s = doc.buffer.snapshot();
        let at = tab.view.primary().range();
        if !at.is_empty() {
            return (at.len() <= 2 * REACH).then(|| String::from_utf8(s.read(at)).ok())?;
        }
        let before = s.read(at.start.saturating_sub(REACH)..at.start);
        let after = s.read(at.start..(at.start + REACH).min(s.len()));
        let from = before.iter().rposition(|b| !in_token(*b)).map_or(0, |i| i + 1);
        let to = after.iter().position(|b| !in_token(*b)).unwrap_or(after.len());
        String::from_utf8([&before[from..], &after[..to]].concat()).ok()
    }

    /// Belirtecin içeriğini yeni sekmede açar.
    pub fn read_jwt(&mut self) {
        let Some(token) = self.token_text().and_then(|t| read(&t)) else {
            return self.toasts.error(self.t(T::NotJwt));
        };
        self.ws.new_untitled();
        self.show_active();
        let Some((_, d)) = self.ws.active_mut() else {
            return;
        };
        if let Some(l) = rp_syntax::languages().iter().find(|l| l.name == "JSON") {
            d.set_language(*l);
        }
        let insert = match memory_eol(d.format.eol) {
            Eol::CrLf => token.json.replace('\n', "\r\n"),
            _ => token.json,
        }
        .into_bytes();
        self.apply_edits(&[Edit { range: 0..0, insert }], vec![Selection::caret(0)]);
        let date = token.expires.and_then(|t| Some((t, rp_ops::utc_date(t)?)));
        let text = match date {
            None => self.t(T::JwtRead).to_owned(),
            Some((t, date)) => {
                let now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
                let key = if t <= now { T::JwtExpired } else { T::JwtExpires };
                fill(self.t(key), &[&date])
            }
        };
        self.toasts.info(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_signed_tokens() {
        // {"alg":"none"} . {"sub":"ş","n":12345678901234567890123,"exp":0}
        let ok = "eyJhbGciOiJub25lIn0.eyJzdWIiOiLFnyIsIm4iOjEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzLCJleHAiOjB9.";
        for t in [
            ok.to_owned(),
            format!(" Bearer {ok}\n"),
            format!("bearer {ok}abc"),
        ] {
            let t = read(&t).unwrap();
            assert_eq!(t.expires, Some(0));
            assert!(t.json.contains("\"sub\": \"ş\"") && t.json.contains("12345678901234567890123"));
            assert!(t.json.find("header") < t.json.find("payload"));
        }
        for t in [
            "",
            "a.b.c",
            "1.2",
            "eyJhbGciOiJub25lIn0.W10.",
            "şşşşşş ş.b.c",
            "a.b.c.d.e",
        ] {
            assert!(read(t).is_none(), "{t}");
        }
    }
}
