//! `.http` dosyaları: istekleri okur, formdaki değişikliği metne geri yazar.
//!
//! Biçim, başka editörlerin de tanıdığı yaygın biçimdir. Testler ve seçenekler yorum satırlarında
//! durduğu için dosya oralarda da çalışır.
pub mod check;
pub mod client;
pub mod send;

use std::ops::Range;

pub const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
/// Daha büyük belgede istek aranmaz.
pub const MAX_FILE: usize = 4 << 20;

pub type Pairs = Vec<(String, String)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Header {
        /// Kapalı başlık dosyada yorum satırı olarak durur ve gönderilmez.
        on: bool,
        name: String,
        value: String,
    },
    /// Başlıkların arasındaki yorum ya da anlaşılmayan satır; olduğu gibi korunur.
    Other(String),
}

/// İsteğin formda düzenlenebilen içeriği.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub method: String,
    pub url: String,
    pub rows: Vec<Row>,
    pub body: String,
    /// `@test` kuralları.
    pub tests: Vec<String>,
    /// Yanıttan alınan değişkenler: ad ve kaynak.
    pub sets: Pairs,
    pub no_redirect: bool,
    pub insecure: bool,
    /// Saniye.
    pub timeout: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub draft: Draft,
    /// `###` satırıyla başlayan bölümün tamamı.
    pub block: Range<usize>,
    /// `###` satırı, satır sonu hariç; ilk istekte olmayabilir.
    title: Option<Range<usize>>,
    /// Ad `# @name` satırından geliyor.
    named_by_tag: bool,
    /// Başlık satırından istek satırına kadar olan kısım.
    intro: Range<usize>,
    pub line: Range<usize>,
    version: String,
    head: Range<usize>,
    body: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// Dosyada `@ad = değer` ile tanımlananlar.
    pub vars: Pairs,
    pub requests: Vec<Request>,
}

fn comment(line: &str) -> Option<&str> {
    let t = line.trim_start();
    t.strip_prefix("//")
        .or_else(|| t.strip_prefix('#'))
        .map(str::trim)
}

pub fn is_name(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn header(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    is_name(name).then(|| (name, value.trim()))
}

pub fn is_method(t: &str) -> bool {
    let custom = !t.is_empty() && t.bytes().all(|b| b.is_ascii_uppercase() || b == b'-');
    custom || METHODS.iter().any(|m| m.eq_ignore_ascii_case(t))
}

/// Yorum satırındaki `@ad değer`.
fn tag(line: &str) -> Option<(&str, &str)> {
    let t = comment(line)?.strip_prefix('@')?;
    let (name, value) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
    Some((name, value.trim()))
}

fn split_set(v: &str) -> Option<(String, String)> {
    let (name, from) = v.split_once('=')?;
    let (name, from) = (name.trim(), from.trim());
    is_name(name).then(|| (name.to_owned(), from.to_owned()))
}

impl Draft {
    /// Formdaki alanlardan birini anlatan satırsa uygular.
    fn read_tag(&mut self, name: &str, value: &str) -> bool {
        match name {
            "test" => self.tests.push(value.to_owned()),
            "set" => match split_set(value) {
                Some(s) => self.sets.push(s),
                None => return false,
            },
            "no-redirect" => self.no_redirect = true,
            "insecure" => self.insecure = true,
            "timeout" => match value.parse() {
                Ok(n) => self.timeout = Some(n),
                Err(_) => return false,
            },
            _ => return false,
        }
        true
    }

    fn tags(&self) -> Vec<String> {
        let mut out = vec![];
        if self.no_redirect {
            out.push("# @no-redirect".to_owned());
        }
        if self.insecure {
            out.push("# @insecure".into());
        }
        if let Some(n) = self.timeout {
            out.push(format!("# @timeout {n}"));
        }
        out.extend(self.tests.iter().map(|t| format!("# @test {}", one_line(t))));
        out.extend(
            self.sets
                .iter()
                .map(|(n, v)| format!("# @set {n} = {}", one_line(v))),
        );
        out
    }

    /// Listede görünen ad.
    pub fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let url = self.url.split_once("://").map_or(self.url.as_str(), |u| u.1);
        url.split('?').next().unwrap_or(url).to_owned()
    }

    pub fn header(&self, wanted: &str) -> Option<&str> {
        self.rows.iter().find_map(|r| match r {
            Row::Header {
                on: true,
                name,
                value,
            } if name.eq_ignore_ascii_case(wanted) => Some(value.as_str()),
            _ => None,
        })
    }
}

fn one_line(t: &str) -> String {
    t.replace(['\r', '\n'], " ").trim().to_owned()
}

#[derive(PartialEq)]
enum Part {
    Intro,
    /// Başka programların isteğe eklediği betik; çalıştırılmaz.
    Script,
    Head,
    Body,
    /// Gövdeden sonraki yanıt betiği.
    After,
}

pub fn parse(t: &str) -> File {
    let mut out = File::default();
    let mut part = Part::Intro;
    // Henüz istek satırı görülmemiş bölüm.
    let new = |at: usize, title: Option<Range<usize>>, from: usize| Request {
        draft: Draft::default(),
        block: at..from,
        title,
        named_by_tag: false,
        intro: from..from,
        line: from..from,
        version: String::new(),
        head: from..from,
        body: from..from,
    };
    let mut r = new(0, None, 0);
    let mut at = 0;
    let finish = |mut r: Request, end: usize, out: &mut File| {
        r.block.end = end;
        if r.draft.url.is_empty() && r.draft.method.is_empty() {
            return;
        }
        if r.body.is_empty() {
            r.body = r.head.end..r.head.end;
        }
        let body = t[r.body.clone()].trim_end();
        r.body.end = r.body.start + body.len();
        r.draft.body = body.replace("\r\n", "\n");
        out.requests.push(r);
    };
    for full in t.split_inclusive('\n') {
        let (from, to) = (at, at + full.len());
        at = to;
        let line = full.trim_end_matches(['\n', '\r']);
        let end = from + line.len();
        if line.starts_with("###") {
            let next = new(from, Some(from..end), to);
            finish(std::mem::replace(&mut r, next), from, &mut out);
            r.draft.name = line.trim_start_matches('#').trim().to_owned();
            part = Part::Intro;
            continue;
        }
        match part {
            Part::After => {}
            Part::Script => {
                if line.contains("%}") {
                    part = Part::Intro;
                }
            }
            Part::Intro => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                } else if let Some((name, value)) = tag(line) {
                    if name == "name" && !value.is_empty() {
                        r.draft.name = value.to_owned();
                        r.named_by_tag = true;
                    } else {
                        r.draft.read_tag(name, value);
                    }
                } else if comment(line).is_some() {
                } else if let Some(v) = trimmed.strip_prefix('@') {
                    out.vars.extend(split_set(v));
                } else if trimmed.starts_with("< {%") {
                    if !trimmed.contains("%}") {
                        part = Part::Script;
                    }
                } else {
                    let first = trimmed.split_whitespace().next().unwrap_or("");
                    let mut rest = trimmed;
                    if is_method(first) {
                        r.draft.method = first.to_ascii_uppercase();
                        rest = trimmed[first.len()..].trim();
                    } else {
                        r.draft.method = "GET".into();
                    }
                    r.draft.url = rest.to_owned();
                    r.take_version();
                    r.intro.end = from;
                    r.line = from..end;
                    r.head = to..to;
                    r.body = to..to;
                    part = Part::Head;
                }
            }
            Part::Head => {
                let trimmed = line.trim();
                let more = line.starts_with([' ', '\t']) && trimmed.starts_with(['?', '&']);
                if trimmed.is_empty() {
                    r.body = to..to;
                    part = Part::Body;
                    continue;
                }
                if more && r.draft.rows.is_empty() {
                    r.draft.url.push_str(trimmed);
                    r.take_version();
                    r.line.end = end;
                    r.head = to..to;
                    continue;
                }
                let (on, text) = match comment(line) {
                    Some(c) => (false, c),
                    None => (true, trimmed),
                };
                r.draft.rows.push(match header(text) {
                    Some((name, value)) => Row::Header {
                        on,
                        name: name.into(),
                        value: value.into(),
                    },
                    None => Row::Other(line.to_owned()),
                });
                r.head.end = to;
            }
            Part::Body => {
                if ["> {%", ">> ", ">>! ", "<> "].iter().any(|p| line.starts_with(p)) {
                    part = Part::After;
                } else {
                    r.body.end = to;
                }
            }
        }
    }
    finish(r, t.len(), &mut out);
    out
}

impl File {
    /// Konumun içinde bulunduğu istek; isteklerin öncesinde ilki.
    pub fn at(&self, pos: usize) -> Option<usize> {
        let n = self.requests.partition_point(|r| r.block.start <= pos);
        (!self.requests.is_empty()).then(|| n.saturating_sub(1))
    }
}

impl Request {
    /// Adresin sonundaki `HTTP/1.1` adresten sayılmaz.
    fn take_version(&mut self) {
        let url = &mut self.draft.url;
        if let Some(i) = url.rfind("HTTP/")
            && (i == 0 || url[..i].ends_with(char::is_whitespace))
            && !url[i..].contains(char::is_whitespace)
        {
            self.version = url.split_off(i);
            url.truncate(url.trim_end().len());
        }
    }

    /// İçerik `new` olsun diye metinde değişmesi gereken en küçük yer. Dokunulmayan bölümler
    /// yazıldıkları gibi kalır.
    pub fn rewrite(&self, t: &str, new: &Draft, eol: &str) -> Option<(Range<usize>, String)> {
        let old = &self.draft;
        let start = self.title.as_ref().map_or(self.intro.start, |r| r.start);
        let end = self.body.end.max(self.head.end);
        let mut out = String::new();
        let mut by_tag = self.named_by_tag;
        if let Some(title) = &self.title {
            if new.name != old.name && !by_tag {
                out.push_str("###");
                if !new.name.is_empty() {
                    out.push(' ');
                    out.push_str(&one_line(&new.name));
                }
            } else {
                out.push_str(&t[title.clone()]);
            }
            out.push_str(&t[title.end..self.intro.start]);
        } else {
            by_tag = true;
        }
        let intro = &t[self.intro.clone()];
        let renamed = by_tag && new.name != old.name;
        if renamed || new.tags() != old.tags() {
            for line in intro.split_inclusive('\n') {
                let known = tag(line).is_some_and(|(name, value)| {
                    (renamed && name == "name") || Draft::default().read_tag(name, value)
                });
                if !known {
                    out.push_str(line);
                }
            }
            if renamed && !new.name.is_empty() {
                out.push_str(&format!("# @name {}{eol}", one_line(&new.name)));
            }
            for tag in new.tags() {
                out.push_str(&tag);
                out.push_str(eol);
            }
        } else {
            out.push_str(intro);
        }
        if (&new.method, &new.url) != (&old.method, &old.url) {
            let version = if self.version.is_empty() { "" } else { " " };
            let url = one_line(&new.url);
            out.push_str(format!("{} {url}{version}{}", new.method, self.version).trim_end());
        } else {
            out.push_str(&t[self.line.clone()]);
        }
        let ended = self.head.start > self.line.end;
        if new.rows != old.rows {
            out.push_str(eol);
            for r in &new.rows {
                match r {
                    Row::Other(t) => out.push_str(t),
                    Row::Header { on, name, value } => {
                        let mark = if *on { "" } else { "# " };
                        out.push_str(format!("{mark}{name}: {}", one_line(value)).trim_end());
                    }
                }
                out.push_str(eol);
            }
        } else {
            out.push_str(&t[self.line.end..self.head.end]);
        }
        if new.body != old.body {
            let closed = out.ends_with('\n');
            if !closed {
                out.push_str(eol);
            }
            if !new.body.is_empty() {
                out.push_str(eol);
                out.push_str(&new.body.replace("\r\n", "\n").replace('\n', eol));
            }
        } else if self.body.end > self.head.end {
            out.push_str(&t[self.head.end..self.body.end]);
        }
        // Belgenin son satırı satır sonsuzsa eklenen başlık da öyle biter.
        if !ended && new.body.is_empty() && new.rows != old.rows {
            out.truncate(out.trim_end_matches(['\r', '\n']).len());
        }
        shrink(&t[start..end], &out).map(|(r, s)| (start + r.start..start + r.end, s))
    }
}

/// İki metnin ortak başı ve sonu dışında kalan kısım.
fn shrink(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let same = |a: &[u8], b: &[u8]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let mut head = same(old.as_bytes(), new.as_bytes());
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let (a, b) = (&old[head..], &new[head..]);
    let tail = a
        .bytes()
        .rev()
        .zip(b.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (mut x, mut y) = (a.len() - tail, b.len() - tail);
    while !a.is_char_boundary(x) || !b.is_char_boundary(y) {
        x += 1;
        y += 1;
    }
    // Satır sonu ikilisi bölünmesin.
    let split = |t: &str, i: usize| t[..i].ends_with('\r') && t[i..].starts_with('\n');
    if split(a, x) || split(b, y) {
        x += 1;
        y += 1;
    }
    let cut = |i: usize| split(old, i) || split(new, i);
    let back = usize::from(head > 0 && cut(head));
    let head = head - back;
    Some((head..head + back + x, new[head..head + back + y].to_owned()))
}

/// Adresteki sorgu parametreleri, yazıldıkları gibi.
pub fn params(url: &str) -> Pairs {
    let url = url.split('#').next().unwrap_or(url);
    let Some((_, q)) = url.split_once('?') else {
        return vec![];
    };
    let pair = |p: &str| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (k.to_owned(), v.to_owned())
    };
    q.split('&').filter(|p| !p.is_empty()).map(pair).collect()
}

pub fn with_params(url: &str, params: &[(String, String)]) -> String {
    let (rest, tail) = match url.split_once('#') {
        Some((r, t)) => (r, format!("#{t}")),
        None => (url, String::new()),
    };
    let mut out = rest.split('?').next().unwrap_or(rest).to_owned();
    // `&` ve `#` değerin içindeyse adresi bölerdi.
    let safe = |t: &str| t.replace('&', "%26").replace('#', "%23");
    let used = params.iter().filter(|(k, v)| !k.is_empty() || !v.is_empty());
    for (i, (k, v)) in used.enumerate() {
        out.push(if i == 0 { '?' } else { '&' });
        out.push_str(&safe(k).replace('=', "%3D"));
        if !v.is_empty() {
            out.push('=');
            out.push_str(&safe(v));
        }
    }
    out + &tail
}

/// Değişkenlerin arandığı yerler; önce gelen geçerlidir.
#[derive(Clone, Default)]
pub struct Scope(pub Vec<Pairs>);

impl Scope {
    fn get(&self, name: &str) -> Option<&str> {
        // Aynı adın son tanımı geçerlidir.
        let find = |p: &'_ Pairs| p.iter().rposition(|(n, _)| n == name);
        self.0.iter().find_map(|p| find(p).map(|i| p[i].1.as_str()))
    }

    /// `{{ad}}` yerlerini doldurur; tanımsız adı hata olarak döner.
    pub fn expand(&self, t: &str) -> Result<String, String> {
        self.fill(t, 0)
    }

    fn fill(&self, t: &str, depth: usize) -> Result<String, String> {
        let mut out = String::with_capacity(t.len());
        let mut rest = t;
        while let Some(i) = rest.find("{{") {
            let Some(len) = rest[i..].find("}}") else { break };
            let name = rest[i + 2..i + len].trim();
            out.push_str(&rest[..i]);
            if let Some(d) = name.strip_prefix('$') {
                out.push_str(&dynamic(d).ok_or_else(|| name.to_owned())?);
            } else {
                // Kendine dönen tanımlar sonsuza dek açılmasın.
                let value = self.get(name).filter(|_| depth < 8);
                out.push_str(&self.fill(value.ok_or_else(|| name.to_owned())?, depth + 1)?);
            }
            rest = &rest[i + len + 2..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

/// Her gönderimde yeniden üretilen değerler.
fn dynamic(name: &str) -> Option<String> {
    let now = || std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
    let mut words = name.split_whitespace();
    Some(match words.next()? {
        "guid" | "uuid" | "random.uuid" => rp_ops::new_guid()?,
        "timestamp" => now().to_string(),
        "isoTimestamp" => rp_ops::utc_date(now())?,
        "datetime" if words.next().is_none_or(|w| w == "iso8601") => rp_ops::utc_date(now())?,
        "randomInt" => {
            let mut bound = |or: i64| words.next().map_or(Some(or), |w| w.parse().ok());
            let (from, to) = (bound(0)?, bound(1000)?);
            let span = u64::try_from(to.checked_sub(from)?).ok().filter(|s| *s > 0)?;
            let id = rp_ops::new_guid()?;
            let n = u64::from_str_radix(id.get(..8)?, 16).ok()?;
            (from + (n % span) as i64).to_string()
        }
        _ => return None,
    })
}

/// Ortam dosyasındaki adlar ve değişkenleri; `extra` özel dosyanın içeriğidir ve üstüne yazar.
pub fn environments(texts: [Option<String>; 2]) -> Vec<(String, Pairs)> {
    let mut out: Vec<(String, Pairs)> = vec![];
    for t in texts.into_iter().flatten() {
        let Ok(serde_json::Value::Object(all)) = serde_json::from_str(&t) else {
            continue;
        };
        for (name, vars) in all {
            let serde_json::Value::Object(vars) = vars else {
                continue;
            };
            let vars = vars.into_iter().map(|(k, v)| match v {
                serde_json::Value::String(s) => (k, s),
                v => (k, v.to_string()),
            });
            match out.iter_mut().find(|e| e.0 == name) {
                Some(e) => e.1.extend(vars),
                None => out.push((name, vars.collect())),
            }
        }
    }
    // Ortak değerler her ortamda geçerlidir ama ortamınki önce gelir.
    if let Some(i) = out.iter().position(|e| e.0 == "$shared") {
        let shared = out.remove(i).1;
        for e in &mut out {
            e.1.splice(0..0, shared.iter().cloned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "@host = https://a.com\n@url={{host}}/v1\n\n# açıklama\n# @timeout 5\nPOST {{url}}/login?x=1\n    &y=2 HTTP/1.1\nAccept: */*\n# X-Off: 1\n# not\n\n{\n  \"a\": 1\n}\n\n### İkinci\n# @test status == 200\n# @set t = body.token\n# @özel dursun\nget https://b.com/ş?q=a b\n\n### boş\n@son = 1\n### Son\nhttps://c.com";

    #[test]
    fn reads_requests() {
        let f = parse(TEXT);
        assert_eq!(f.vars.len(), 3);
        assert_eq!(f.requests.len(), 3);
        let d = &f.requests[0].draft;
        assert_eq!((d.method.as_str(), d.timeout), ("POST", Some(5)));
        assert_eq!(d.url, "{{url}}/login?x=1&y=2");
        assert_eq!(d.rows.len(), 3);
        assert_eq!(d.body, "{\n  \"a\": 1\n}");
        assert_eq!(d.header("accept"), Some("*/*"));
        assert_eq!(d.header("x-off"), None);
        let d = &f.requests[1].draft;
        assert_eq!((d.name.as_str(), d.method.as_str()), ("İkinci", "GET"));
        assert_eq!(d.tests, ["status == 200"]);
        assert_eq!(d.sets, [("t".into(), "body.token".into())]);
        assert_eq!(d.url, "https://b.com/ş?q=a b");
        assert_eq!(f.requests[2].draft.title(), "Son");
        assert_eq!(f.at(0), Some(0));
        assert_eq!(f.at(TEXT.len()), Some(2));
        assert_eq!(parse("# yok\n").requests.len(), 0);
    }

    #[test]
    fn foreign_scripts_are_not_sent() {
        let t = "< {%\n GET x\n%}\nGET a.com HTTP/2\nA: b\n\ngövde\n\n> {% client.log() %}\ndevam\n";
        let r = &parse(t).requests[0];
        assert_eq!((r.draft.url.as_str(), r.version.as_str()), ("a.com", "HTTP/2"));
        assert_eq!(r.draft.body, "gövde");
    }

    /// Değişikliği uygular, yeniden okur ve istenenin çıktığını denetler.
    fn change(t: &str, i: usize, f: impl Fn(&mut Draft)) -> String {
        let file = parse(t);
        let mut d = file.requests[i].draft.clone();
        f(&mut d);
        let mut out = t.to_owned();
        let eol = if t.contains("\r\n") { "\r\n" } else { "\n" };
        if let Some((r, s)) = file.requests[i].rewrite(t, &d, eol) {
            out.replace_range(r, &s);
        }
        let again = parse(&out);
        assert_eq!(again.requests[i].draft, d, "{out}");
        assert_eq!(again.requests.len(), file.requests.len());
        for (j, (a, b)) in again.requests.iter().zip(&file.requests).enumerate() {
            assert!(j == i || a.draft == b.draft);
        }
        assert_eq!(out.matches('\r').count() > 0, t.contains('\r'));
        out
    }

    #[test]
    fn edits_touch_only_their_part() {
        let header = |n: &str, v: &str| Row::Header {
            on: true,
            name: n.into(),
            value: v.into(),
        };
        for t in [TEXT.to_owned(), TEXT.replace('\n', "\r\n")] {
            for i in 0..3 {
                assert_eq!(change(&t, i, |_| {}), t);
                change(&t, i, |d| d.url = "http://ş.com/?ğ".into());
                change(&t, i, |d| d.method = "PATCH".into());
                change(&t, i, |d| d.name = "Yeni ad".into());
                change(&t, i, |d| d.body = "a=1\n\nb".into());
                change(&t, i, |d| d.body.clear());
                change(&t, i, |d| d.rows.push(header("X-A", "1")));
                change(&t, i, |d| d.rows.clear());
                change(&t, i, |d| d.tests.push("time < 100".into()));
                change(&t, i, |d| {
                    d.insecure = true;
                    d.timeout = None;
                    d.sets.clear();
                });
                let out = change(&t, i, |d| {
                    d.rows.push(header("X-A", "1"));
                    d.body = "ş".into();
                });
                change(&out, i, |d| d.body = "ğ".into());
            }
            let out = change(&t, 1, |d| d.tests.clear());
            assert!(out.contains("# @özel dursun") && !out.contains("@test"));
        }
        assert_eq!(
            change("GET a", 0, |d| d.rows.push(header("A", "b"))),
            "GET a\nA: b"
        );
        assert_eq!(change("GET a", 0, |d| d.body = "x".into()), "GET a\n\nx");
        assert_eq!(
            change("GET a\n", 0, |d| d.name = "x".into()),
            "# @name x\nGET a\n"
        );
    }

    #[test]
    fn query_parameters_round_trip() {
        let p = params("http://a/?x=1&y&&z=a=b#k?m=1");
        assert_eq!(p.len(), 3);
        assert_eq!(p[2], ("z".into(), "a=b".into()));
        assert_eq!(with_params("http://a/?q#k", &p), "http://a/?x=1&y&z=a=b#k");
        assert_eq!(with_params("a", &[("a&".into(), "#".into())]), "a?a%26=%23");
        assert_eq!(with_params("a?b=1", &[]), "a");
    }

    #[test]
    fn variables() {
        let s = Scope(vec![
            vec![("a".into(), "1".into()), ("a".into(), "2".into())],
            vec![("a".into(), "x".into()), ("b".into(), "<{{ a }}>".into())],
            vec![("d".into(), "{{d}}".into())],
        ]);
        assert_eq!(s.expand("{{b}}-{{a}} {{").unwrap(), "<2>-2 {{");
        assert_eq!(s.expand("{{yok}}").unwrap_err(), "yok");
        assert_eq!(s.expand("{{d}}").unwrap_err(), "d");
        assert_eq!(s.expand("{{$guid}}").unwrap().len(), 36);
        let n: i64 = s.expand("{{$randomInt 5 8}}").unwrap().parse().unwrap();
        assert!((5..8).contains(&n));
        assert!(s.expand("{{$randomInt 8 5}}").is_err() && s.expand("{{$x}}").is_err());
    }

    #[test]
    fn environments_merge() {
        let e = environments([
            Some(r#"{"$shared":{"a":"0","n":1},"dev":{"a":"1"},"x":3}"#.into()),
            Some(r#"{"dev":{"key":"gizli"}}"#.into()),
        ]);
        assert_eq!(e.len(), 1);
        let s = Scope(vec![e[0].1.clone()]);
        assert_eq!(s.expand("{{a}}{{n}}{{key}}").unwrap(), "11gizli");
        assert!(environments([Some("{".into()), None]).is_empty());
    }
}
