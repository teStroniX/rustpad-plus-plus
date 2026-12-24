//! Yanıtın sınanması: `status == 200`, `header Content-Type contains json`, `body.id exists`.
use super::Scope;
use super::send::Response;
use regex_lite::matches;
use serde_json::Value;

/// Bir kuralın sonucu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub rule: String,
    pub ok: bool,
    /// Kural geçmediyse yanıtta bulunan değer; değer yoksa boştur.
    pub got: Option<String>,
    /// Kural okunamadı.
    pub broken: bool,
}

const OPS: &[&str] = &["==", "!=", "<=", ">=", "<", ">", "contains", "matches", "exists"];
/// Sonuçta gösterilen en uzun değer.
const SHOWN: usize = 200;

/// Yanıttan okunan değer.
enum Got {
    Text(String),
    Json(Value),
}

impl Got {
    fn text(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Json(Value::String(s)) => s.clone(),
            Self::Json(v) => v.to_string(),
        }
    }
}

/// `a.b[0]["c d"]` yolunun adımları.
fn steps(path: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    let mut rest = path;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('[') {
            let quote = r.chars().next().filter(|c| matches!(c, '"' | '\''));
            let (step, after) = match quote {
                Some(q) => r[1..].split_once(&format!("{q}]"))?,
                None => r.split_once(']')?,
            };
            out.push(step.trim().to_owned());
            rest = after;
        } else {
            let r = rest.strip_prefix('.').unwrap_or(rest);
            let end = r.find(['.', '[']).unwrap_or(r.len());
            if end == 0 {
                return None;
            }
            out.push(r[..end].to_owned());
            rest = &r[end..];
        }
    }
    Some(out)
}

fn field(root: &Value, path: &str) -> Option<Value> {
    let steps = steps(path)?;
    let mut at = root;
    for (i, s) in steps.iter().enumerate() {
        let next = match at {
            Value::Array(a) => s.parse::<usize>().ok().and_then(|n| a.get(n)),
            Value::Object(o) => o.get(s),
            _ => None,
        };
        match next {
            Some(v) => at = v,
            None if s == "length" && i + 1 == steps.len() => {
                let n = match at {
                    Value::Array(a) => a.len(),
                    Value::String(t) => t.chars().count(),
                    _ => return None,
                };
                return Some(n.into());
            }
            None => return None,
        }
    }
    Some(at.clone())
}

/// `Err` kaynağın adı bilinmiyor, `None` yanıtta böyle bir değer yok demektir.
fn read(subject: &str, r: &Response) -> Result<Option<Got>, ()> {
    let text = |t: String| Ok(Some(Got::Text(t)));
    let subject = subject.trim();
    let (word, rest) = subject.split_once(char::is_whitespace).unwrap_or((subject, ""));
    match word {
        "status" if rest.is_empty() => return text(r.status.to_string()),
        "time" if rest.is_empty() => return text(r.time.as_millis().to_string()),
        "size" if rest.is_empty() => return text(r.size.to_string()),
        "header" if !rest.trim().is_empty() => {
            let name = rest.trim();
            let mut all = r.headers.iter().filter(|h| h.0.eq_ignore_ascii_case(name));
            return Ok(all.next().map(|h| Got::Text(h.1.clone())));
        }
        "body" if rest.is_empty() => return text(r.text()),
        _ => {}
    }
    let path = subject.strip_prefix("body").or_else(|| subject.strip_prefix('$'));
    let path = path
        .filter(|p| p.is_empty() || p.starts_with(['.', '[']))
        .ok_or(())?;
    if steps(path).is_none() {
        return Err(());
    }
    let json: Option<Value> = serde_json::from_str(r.text().trim_start_matches('\u{feff}')).ok();
    Ok(json.and_then(|v| field(&v, path)).map(Got::Json))
}

/// `@set` için yanıttaki değer.
pub fn value(subject: &str, r: &Response) -> Option<String> {
    read(subject, r).ok().flatten().map(|g| g.text())
}

/// Kuralı kaynak, işlem ve beklenen değere böler; tırnak ve köşeli ayraç içine bakılmaz.
fn split(rule: &str) -> Option<(&str, &str, &str)> {
    let mut quote = None;
    let mut depth = 0;
    for (i, c) in rule.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => depth -= 1,
            (None, _) if depth <= 0 => {
                let rest = &rule[i..];
                let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) else {
                    continue;
                };
                let after = &rest[op.len()..];
                let word = op.starts_with(char::is_alphabetic);
                let apart = rule[..i].ends_with(char::is_whitespace)
                    && (after.is_empty() || after.starts_with(char::is_whitespace));
                if (!word || apart) && !rule[..i].trim().is_empty() {
                    return Some((rule[..i].trim(), op, after.trim()));
                }
            }
            _ => {}
        }
    }
    None
}

fn unquote(t: &str) -> String {
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        return serde_json::from_str(t).unwrap_or_else(|_| t[1..t.len() - 1].to_owned());
    }
    let inner = t.strip_prefix('\'').and_then(|t| t.strip_suffix('\''));
    inner.unwrap_or(t).to_owned()
}

fn equal(got: &Got, raw: &str, want: &str) -> bool {
    if let Got::Json(v) = got {
        // Tırnaklı beklenen değer metindir; `"5"` ile 5 aynı sayılmaz.
        if raw.starts_with('"') {
            return v.as_str() == Some(want);
        }
        if let Ok(w) = serde_json::from_str::<Value>(raw)
            && *v == w
        {
            return true;
        }
    }
    let text = got.text();
    let number = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let is_text = matches!(got, Got::Json(Value::String(_)));
    match (number(&text), number(want)) {
        // Uzun kimlik numaraları ondalık sayıya çevrilince birbirine karışır.
        (Some(a), Some(b)) if !is_text && a.abs() < 9e15 => a == b,
        _ => text == want,
    }
}

pub fn check(rule: &str, r: &Response, scope: &Scope) -> Checked {
    let mut out = Checked {
        rule: rule.to_owned(),
        ok: false,
        got: None,
        broken: false,
    };
    let broken = |out: Checked| Checked { broken: true, ..out };
    // `status 200` kısaltması.
    let short = || {
        let (a, b) = rule.trim().split_once(char::is_whitespace)?;
        (a == "status").then_some((a, "==", b.trim()))
    };
    let Some((subject, op, raw)) = split(rule).or_else(short) else {
        return broken(out);
    };
    if (op == "exists") != raw.is_empty() {
        return broken(out);
    }
    let Ok(raw) = scope.expand(raw) else {
        return broken(out);
    };
    let Ok(got) = read(subject, r) else {
        return broken(out);
    };
    let want = unquote(&raw);
    let Some(got) = got else {
        out.ok = op == "!=";
        return out;
    };
    let text = got.text();
    let numbers = || Some((text.trim().parse::<f64>().ok()?, want.trim().parse::<f64>().ok()?));
    let ok = match op {
        "exists" => Some(true),
        "==" => Some(equal(&got, &raw, &want)),
        "!=" => Some(!equal(&got, &raw, &want)),
        "contains" => Some(text.contains(&want)),
        "matches" => matches(&want, &text),
        _ => Some(numbers().is_some_and(|(a, b)| match op {
            "<" => a < b,
            ">" => a > b,
            "<=" => a <= b,
            _ => a >= b,
        })),
    };
    let Some(ok) = ok else { return broken(out) };
    out.ok = ok;
    if !ok {
        let mut shown: String = text.chars().take(SHOWN).collect();
        if shown.len() < text.len() {
            shown.push('…');
        }
        out.got = Some(shown);
    }
    out
}

/// Düzenli ifade, aramanın kullandığı motorla sınanır.
mod regex_lite {
    use rp_search::{Cancel, Matcher, Query};

    pub fn matches(pattern: &str, text: &str) -> Option<bool> {
        let query = Query {
            pattern: pattern.to_owned(),
            regex: true,
            case_sensitive: true,
            ..Default::default()
        };
        let m = Matcher::new(&query).ok()?;
        let s = rp_text::Buffer::from_bytes(text.as_bytes().to_vec()).snapshot();
        let mut found = false;
        m.for_each(&s, 0..s.len(), &Cancel::default(), &mut |_| {
            found = true;
            false
        });
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rules() {
        let body = r#"{"id":5,"ad":"Ş == 1","u":{"t":["a",{"x y":null}]},"s":"5","b":true,"n":12345678901234567891}"#;
        let r = Response {
            status: 201,
            headers: vec![("Content-Type".into(), "application/json; charset=utf-8".into())],
            body: body.into(),
            size: 42,
            time: Duration::from_millis(120),
            ..Default::default()
        };
        let scope = Scope(vec![vec![("n".into(), "5".into())]]);
        for (rule, ok) in [
            ("status == 201", true),
            ("status 201", true),
            ("status==200", false),
            ("status >= 200", true),
            ("time < 100", false),
            ("size <= 42", true),
            ("header content-type contains json", true),
            ("header content-type matches ^application/", true),
            ("header X exists", false),
            ("header X != 1", true),
            ("body contains \"id\":5", true),
            ("body.id == 5.0", true),
            ("body.id == {{n}}", true),
            ("body.id == \"5\"", false),
            ("body.s == 5", true),
            ("$.ad == \"Ş == 1\"", true),
            ("body.ad == Ş == 1", true),
            ("body.u.t[0] == a", true),
            ("body.u.t[1][\"x y\"] == null", true),
            ("body.u.t[1][\"x y\"] exists", true),
            ("body.u.t.length == 2", true),
            ("body.u.t == [\"a\", {\"x y\": null}]", true),
            ("body.b == true", true),
            ("body.n == 12345678901234567891", true),
            ("body.n == 12345678901234567892", false),
            ("body.yok exists", false),
            ("body.id > 4", true),
            ("body.ad > 4", false),
        ] {
            let c = check(rule, &r, &scope);
            assert!(c.ok == ok && !c.broken, "{rule}: {c:?}");
        }
        for rule in [
            "",
            "status",
            "foo == 1",
            "status ==",
            "body.id == {{yok}}",
            "body matches (",
            "body.. == 1",
        ] {
            assert!(check(rule, &r, &scope).broken, "{rule}");
        }
        assert_eq!(check("status == 1", &r, &scope).got.as_deref(), Some("201"));
        assert_eq!(value("body.ad", &r).as_deref(), Some("Ş == 1"));
        assert_eq!(
            value("header Content-type", &r).as_deref(),
            Some("application/json; charset=utf-8")
        );
        assert_eq!(value("body.x", &r), None);
    }
}
