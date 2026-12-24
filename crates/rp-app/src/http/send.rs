//! İsteğin sistemin `curl` programıyla gönderilmesi.
//!
//! Adres, başlıklar ve gövde komut satırına yazılmaz; oradan başka programlar okuyabilirdi.
use super::{Draft, Row, Scope};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Yanıtın okunan en büyük kısmı.
const MAX_RESPONSE: usize = 50 << 20;
const MAX_UPLOAD: u64 = 200 << 20;
/// `curl` ayar satırlarının uzunluğunu sınırlar; daha büyük gövde dosyadan okutulur.
const INLINE: usize = 32 << 10;
/// Saniye.
pub const TIMEOUT: u32 = 60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    /// `HTTP/1.1 200 OK` satırındaki açıklama; HTTP/2'de bulunmaz.
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub size: usize,
    /// Yanıt sınırı aştı, gövde yarım.
    pub cut: bool,
    pub time: Duration,
    /// Yönlendirme izlendiyse sonunda varılan adres.
    pub moved: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NoTool,
    Cancelled,
    /// Tanımsız değişken.
    Variable(String),
    /// Adres yok ya da `http` dışında bir şemada.
    Address,
    /// Anlaşılmayan başlık satırı.
    Line(String),
    /// Gövdeye konacak dosya okunamadı.
    File(String),
    Certificate(String),
    Network(String),
}

/// Süren gönderim; başka iş parçacığından durdurulur.
#[derive(Clone, Default)]
pub struct Handle(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    cancelled: bool,
    child: Option<Child>,
}

impl Handle {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn cancel(&self) {
        let mut s = self.lock();
        s.cancelled = true;
        if let Some(c) = &mut s.child {
            let _ = c.kill();
        }
    }
}

/// Değişkenleri doldurulmuş, gönderilmeye hazır istek.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    follow: bool,
    insecure: bool,
    timeout: u32,
}

/// Adreste bulunamayacak karakterleri kodlar; kodlanmış olanlara dokunmaz.
fn address(url: &str) -> Result<String, Failure> {
    let url = url.trim();
    let url = match url.split_once("://") {
        Some((s, _)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => url.to_owned(),
        // Şema yalnızca sorgudaki bir adreste geçiyor olabilir.
        Some((s, _)) if !s.contains(['/', '?', '.']) => return Err(Failure::Address),
        _ => format!("http://{url}"),
    };
    let from = url.find("://").map_or(0, |i| i + 3);
    let host = url[from..].find(['/', '?', '#']).map_or(url.len(), |i| from + i);
    if host == from || url[..host].contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(Failure::Address);
    }
    let mut out = url[..host].to_owned();
    for b in url[host..].bytes() {
        if b <= b' ' || b >= 0x7F || b"\"<>\\^`{|}".contains(&b) {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    Ok(out)
}

/// `Basic kullanıcı parola` ya da `Basic kullanıcı:parola` yazılabilsin diye kodlamayı yapar.
fn authorization(value: String) -> String {
    let Some((scheme, rest)) = value.split_once(' ') else {
        return value;
    };
    let rest = rest.trim();
    if !scheme.eq_ignore_ascii_case("basic") || !rest.contains([' ', ':']) {
        return value;
    }
    let pair = match (rest.find(' '), rest.find(':')) {
        (Some(s), c) if c.is_none_or(|c| s < c) => format!("{}:{}", &rest[..s], rest[s + 1..].trim_start()),
        _ => rest.to_owned(),
    };
    format!("Basic {}", rp_ops::base64_encode(pair.as_bytes()))
}

fn read_file(name: &str, dir: Option<&Path>) -> Result<Vec<u8>, Failure> {
    let path = dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
    let fail = |e: String| Failure::File(format!("{}: {e}", path.display()));
    let meta = fs::metadata(&path).map_err(|e| fail(e.to_string()))?;
    if !meta.is_file() || meta.len() > MAX_UPLOAD {
        return Err(fail(format!("{} B", meta.len())));
    }
    fs::read(&path).map_err(|e| fail(e.to_string()))
}

/// Gövdeyi hazırlar; `< ./dosya` satırlarının yerine dosyanın içeriği gelir.
fn body(text: &str, kind: &str, scope: &Scope, dir: Option<&Path>) -> Result<Vec<u8>, Failure> {
    let kind = kind.to_ascii_lowercase();
    // Form alanları okunaklı olsun diye satırlara bölünebilir.
    let form = kind.starts_with("application/x-www-form-urlencoded");
    let eol = match kind.starts_with("multipart/") {
        _ if form => "",
        true => "\r\n",
        false => "\n",
    };
    let fill = |t: &str| scope.expand(t).map_err(Failure::Variable);
    let mut out = vec![];
    // Değişken birden çok satıra yayılmaz; satır satır doldurmak yeterlidir.
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.extend_from_slice(eol.as_bytes());
        }
        if let Some(name) = line.strip_prefix("< ") {
            out.extend(read_file(fill(name.trim())?.as_str(), dir)?);
        } else if let Some(name) = line.strip_prefix("<@ ") {
            let bytes = read_file(fill(name.trim())?.as_str(), dir)?;
            match String::from_utf8(bytes) {
                Ok(t) => out.extend(fill(&t)?.into_bytes()),
                Err(e) => out.extend(e.into_bytes()),
            }
        } else {
            let line = if form { line.trim() } else { line };
            out.extend(fill(line)?.into_bytes());
        }
    }
    // Çok parçalı gövde satır sonuyla biter.
    if !eol.is_empty() && kind.starts_with("multipart/") && !out.is_empty() {
        out.extend_from_slice(eol.as_bytes());
    }
    Ok(out)
}

pub fn prepare(d: &Draft, scope: &Scope, dir: Option<&Path>) -> Result<Outgoing, Failure> {
    let fill = |t: &str| {
        let t = scope.expand(t).map_err(Failure::Variable)?;
        Ok::<_, Failure>(t.replace(char::is_control, " ").trim().to_owned())
    };
    let url = address(&fill(&d.url)?)?;
    let mut headers = vec![];
    for r in &d.rows {
        match r {
            Row::Header {
                on: true,
                name,
                value,
            } if !name.is_empty() => {
                let mut value = fill(value)?;
                if name.eq_ignore_ascii_case("authorization") {
                    value = authorization(value);
                }
                headers.push((name.clone(), value));
            }
            Row::Other(t) if super::comment(t).is_none() => return Err(Failure::Line(t.clone())),
            _ => {}
        }
    }
    let has = |n: &str| {
        headers
            .iter()
            .find(|h| h.0.eq_ignore_ascii_case(n))
            .map(|h| h.1.clone())
    };
    let body = body(&d.body, &has("content-type").unwrap_or_default(), scope, dir)?;
    if !body.is_empty() && has("content-type").is_none() {
        let json = matches!(body.trim_ascii_start().first(), Some(b'{' | b'['))
            && serde_json::from_slice::<serde::de::IgnoredAny>(&body).is_ok();
        if json {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
    }
    Ok(Outgoing {
        method: d.method.clone(),
        url,
        headers,
        body,
        follow: !d.no_redirect,
        insecure: d.insecure,
        timeout: d.timeout.unwrap_or(TIMEOUT),
    })
}

fn quoted(t: &str) -> String {
    let mut out = String::with_capacity(t.len() + 2);
    out.push('"');
    for c in t.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Outgoing {
    fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|h| h.0.eq_ignore_ascii_case(name))
    }

    /// `inline`: gövde ayarların içine yazılır, yoksa `body` dosyasından okunur.
    fn config(&self, inline: Option<&str>) -> String {
        let mut out = String::new();
        let mut set = |k: &str, v: &str| out.push_str(&format!("{k} = {}\n", quoted(v)));
        set("url", &self.url);
        let sends = matches!(self.method.as_str(), "POST" | "PUT" | "PATCH");
        let data = self.method != "HEAD" && (sends || !self.body.is_empty());
        // Yönlendirmede yöntemi `curl` seçebilsin diye gerekmedikçe yazılmaz.
        match self.method.as_str() {
            "HEAD" => {}
            "GET" if !data => {}
            "POST" => {}
            m => set("request", m),
        }
        for (n, v) in &self.headers {
            let line = if v.is_empty() {
                format!("{n};")
            } else {
                format!("{n}: {v}")
            };
            set("header", &line);
        }
        if data {
            match inline {
                Some(t) => set("data-raw", t),
                None => set("data-binary", "@body"),
            }
            for n in ["Content-Type", "Expect"] {
                if !self.has(n) {
                    set("header", &format!("{n}:"));
                }
            }
        }
        if !self.has("User-Agent") {
            set("user-agent", "rustpad-plus-plus");
        }
        set("max-time", &self.timeout.max(1).to_string());
        if self.method == "HEAD" {
            out.push_str("head\n");
        }
        if self.follow {
            out.push_str("location\n");
        }
        if self.insecure {
            out.push_str("insecure\n");
        }
        if !self.has("Accept-Encoding") {
            out.push_str("compressed\n");
        }
        out
    }

    /// Uçbirime yapıştırılabilecek `curl` komutu.
    pub fn command(&self) -> String {
        let q = |t: &str| format!("'{}'", t.replace('\'', "'\\''"));
        let mut out = format!("curl {}", q(&self.url));
        match self.method.as_str() {
            "GET" if self.body.is_empty() => {}
            "HEAD" => out.push_str(" --head"),
            m => out.push_str(&format!(" -X {m}")),
        }
        for (n, v) in &self.headers {
            let line = if v.is_empty() {
                format!("{n};")
            } else {
                format!("{n}: {v}")
            };
            out.push_str(&format!(" \\\n  -H {}", q(&line)));
        }
        if !self.body.is_empty() && self.method != "HEAD" {
            out.push_str(&format!(
                " \\\n  --data-raw {}",
                q(&String::from_utf8_lossy(&self.body))
            ));
        }
        if self.follow {
            out.push_str(" \\\n  --location");
        }
        if self.insecure {
            out.push_str(" \\\n  --insecure");
        }
        out
    }
}

/// Gönderim süresince kullanılan, sonunda silinen klasör.
struct Temp(PathBuf);

impl Temp {
    fn new(parent: &Path) -> io::Result<Self> {
        // Yarıda kesilen gönderimlerden kalanlar temizlenir.
        let old = |m: fs::Metadata| m.modified().ok().and_then(|t| t.elapsed().ok());
        for e in fs::read_dir(parent).into_iter().flatten().flatten() {
            if e.metadata()
                .ok()
                .and_then(old)
                .is_some_and(|a| a > Duration::from_secs(86_400))
            {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        let id = rp_ops::new_guid().ok_or_else(|| io::Error::other("random"))?;
        let path = parent.join(id);
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn first_line(stderr: &str) -> String {
    let line = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("curl");
    let line = line.strip_prefix("curl: ").unwrap_or(line);
    line.chars().take(400).collect()
}

/// İsteği gönderir ve yanıtı bekler. `jar`: önceki yanıtların çerezleri.
pub fn send(o: &Outgoing, jar: &mut String, temp: &Path, h: &Handle) -> Result<Response, Failure> {
    let io_error = |e: io::Error| Failure::Network(e.to_string());
    let dir = Temp::new(temp).map_err(io_error)?;
    fs::write(dir.0.join("cookies"), jar.as_bytes()).map_err(io_error)?;
    // Ayar metni ikili veriyi taşıyamaz.
    let plain = |b: &&str| b.len() <= INLINE && !b.contains(['\0', '\x1A']);
    let inline = std::str::from_utf8(&o.body).ok().filter(plain);
    if inline.is_none() {
        fs::write(dir.0.join("body"), &o.body).map_err(io_error)?;
    }
    let mut c = crate::platform::curl();
    c.args(["-sS", "--include", "--globoff", "--suppress-connect-headers"]);
    c.args(["--proto", "=http,https", "--proto-redir", "=http,https"]);
    c.args([
        "--connect-timeout",
        "20",
        "--cookie",
        "cookies",
        "--cookie-jar",
        "cookies",
    ]);
    c.args([
        "--write-out",
        "%{stderr}\nrp %{num_redirects} %{time_total} %{url_effective}\n",
    ]);
    // Yol komut satırına ve ayarlara girmesin diye dosyalar çalışma klasöründedir.
    c.args(["--config", "-"]).current_dir(&dir.0);
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let (stdin, stdout, stderr) = {
        let mut state = h.lock();
        if state.cancelled {
            return Err(Failure::Cancelled);
        }
        let mut child = c.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Failure::NoTool,
            _ => io_error(e),
        })?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        state.child = Some(child);
        pipes
    };
    let errors = std::thread::spawn(move || {
        let mut out = vec![];
        if let Some(e) = stderr {
            let _ = e.take(1 << 20).read_to_end(&mut out);
        }
        String::from_utf8_lossy(&out).into_owned()
    });
    if let Some(mut i) = stdin {
        // Program ayarları okumadan kapandıysa nedenini kendisi yazar.
        let _ = i.write_all(o.config(inline).as_bytes());
    }
    let mut raw = vec![];
    if let Some(s) = stdout {
        let _ = s.take(MAX_RESPONSE as u64 + 1).read_to_end(&mut raw);
    }
    let cut = raw.len() > MAX_RESPONSE;
    let (cancelled, child) = {
        let mut state = h.lock();
        (state.cancelled, state.child.take())
    };
    let status = child.map(|mut c| {
        if cut {
            let _ = c.kill();
        }
        c.wait()
    });
    let errors = errors.join().unwrap_or_default();
    if cancelled {
        return Err(Failure::Cancelled);
    }
    let code = status.and_then(Result::ok).and_then(|s| s.code());
    if code != Some(0) && !cut {
        let text = first_line(&errors);
        return Err(match code {
            Some(60 | 77) => Failure::Certificate(text),
            Some(3) => Failure::Address,
            _ => Failure::Network(text),
        });
    }
    let info = errors.lines().rev().find_map(|l| l.strip_prefix("rp "));
    let mut info = info.unwrap_or_default().splitn(3, ' ');
    let redirects: usize = info.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let time = info.next().and_then(|n| n.replace(',', ".").parse().ok());
    let time = time.and_then(|t| Duration::try_from_secs_f64(t).ok());
    let mut r = split(raw, redirects).ok_or_else(|| Failure::Network("HTTP?".into()))?;
    r.cut = cut;
    r.time = time.unwrap_or_else(|| started.elapsed());
    r.moved = info.next().filter(|_| redirects > 0).map(str::to_owned);
    if let Ok(t) = fs::read_to_string(dir.0.join("cookies")) {
        *jar = t;
    }
    Ok(r)
}

/// Başlıkları gövdeden ayırır. İzlenen yönlendirmelerin ve ara yanıtların başlıkları atlanır.
fn split(raw: Vec<u8>, mut redirects: usize) -> Option<Response> {
    let mut at = 0;
    loop {
        let rest = &raw[at..];
        if !rest.starts_with(b"HTTP/") {
            return None;
        }
        let mut end = 0;
        let mut lines = vec![];
        for l in rest.split_inclusive(|b| *b == b'\n') {
            end += l.len();
            let l = l.trim_ascii_end();
            if l.is_empty() {
                break;
            }
            lines.push(String::from_utf8_lossy(l).into_owned());
        }
        at += end;
        let mut words = lines.first()?.splitn(3, ' ');
        let status: u16 = words.nth(1)?.trim().parse().ok()?;
        let reason = words.next().unwrap_or("").trim().to_owned();
        if (100..200).contains(&status) && status != 101 && at < raw.len() {
            continue;
        }
        if redirects > 0 {
            redirects -= 1;
            continue;
        }
        let pair = |l: &String| {
            let (n, v) = l.split_once(':')?;
            Some((n.trim().to_owned(), v.trim().to_owned()))
        };
        let body = raw[at..].to_vec();
        return Some(Response {
            status,
            reason,
            headers: lines[1..].iter().filter_map(pair).collect(),
            size: body.len(),
            body,
            ..Default::default()
        });
    }
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut all = self.headers.iter().filter(|h| h.0.eq_ignore_ascii_case(name));
        all.next().map(|h| h.1.as_str())
    }

    /// Gövdenin metni, bildirilen karakter kümesiyle.
    pub fn text(&self) -> String {
        let kind = self.header("content-type").unwrap_or("").to_ascii_lowercase();
        let label = kind.split("charset=").nth(1).map(|c| {
            let c = c.split(';').next().unwrap_or(c);
            c.trim().trim_matches('"').to_owned()
        });
        let encoding = label.and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes()));
        encoding
            .unwrap_or(encoding_rs::UTF_8)
            .decode(&self.body)
            .0
            .into_owned()
    }

    pub fn is_binary(&self) -> bool {
        let head = &self.body[..self.body.len().min(8192)];
        let kind = self.header("content-type").unwrap_or("").to_ascii_lowercase();
        head.contains(&0) && !kind.contains("utf-16")
    }

    /// Gövdenin dili: `JSON`, `HTML`, `XML` ya da düz metin için `None`.
    pub fn language(&self) -> Option<&'static str> {
        let kind = self.header("content-type").unwrap_or("").to_ascii_lowercase();
        let kind = kind.split(';').next().unwrap_or("").trim();
        let first = self.body.trim_ascii_start().first();
        Some(match kind {
            _ if kind.ends_with("json") => "JSON",
            _ if kind.ends_with("html") => "HTML",
            _ if kind.ends_with("xml") => "XML",
            _ if kind.ends_with("javascript") => "JavaScript",
            "text/css" => "CSS",
            _ if matches!(first, Some(b'{' | b'[')) => "JSON",
            _ => return None,
        })
    }

    /// Okunaklı hale getirilmiş gövde.
    pub fn pretty(&self) -> String {
        let text = self.text();
        if self.language() == Some("JSON")
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
            && let Ok(p) = serde_json::to_string_pretty(&v)
        {
            return p;
        }
        text
    }
}

/// Sunucunun yazmadığı durum açıklaması.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        409 => "Conflict",
        410 => "Gone",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for (a, b) in [
            (
                "https://a.com/ş?q=a b&c=%20",
                "https://a.com/%C5%9F?q=a%20b&c=%20",
            ),
            ("localhost:5000/x", "http://localhost:5000/x"),
            ("a.com/?u=https://b", "http://a.com/?u=https://b"),
            ("HTTP://a?{x}", "HTTP://a?%7Bx%7D"),
        ] {
            assert_eq!(address(a).unwrap(), b);
        }
        for a in ["", "file:///c:/x", "ftp://a", "https://", "a b.com"] {
            assert!(address(a).is_err(), "{a}");
        }
    }

    #[test]
    fn requests_are_prepared() {
        let t = "POST {{h}}/a\nAuthorization: Basic ali gi:zli\nX-Empty:\n# X-Off: 1\nContent-Type: application/x-www-form-urlencoded\n\na=1\n&b={{h}}";
        let d = &super::super::parse(t).requests[0].draft;
        let scope = Scope(vec![vec![("h".into(), "a.com".into())]]);
        let o = prepare(d, &scope, None).unwrap();
        assert_eq!(o.body, b"a=1&b=a.com");
        assert_eq!(
            o.headers[0].1,
            format!("Basic {}", rp_ops::base64_encode(b"ali:gi:zli"))
        );
        assert_eq!(o.headers.len(), 3);
        let c = o.config(Some("a\"\\\n"));
        assert!(c.contains("header = \"X-Empty;\"\n") && c.contains("data-raw = \"a\\\"\\\\\\n\"\n"));
        assert!(!c.contains("request ="));
        assert_eq!(
            prepare(d, &Scope::default(), None),
            Err(Failure::Variable("h".into()))
        );
        assert_eq!(authorization("Basic YTpi".into()), "Basic YTpi");
        assert_eq!(authorization("Bearer a b".into()), "Bearer a b");
        assert!(
            o.command()
                .starts_with("curl 'http://a.com/a' -X POST \\\n  -H 'Authorization: Basic ")
        );
        let bad = &super::super::parse("GET a\nbozuk satır\n").requests[0].draft;
        assert_eq!(
            prepare(bad, &scope, None),
            Err(Failure::Line("bozuk satır".into()))
        );
    }

    #[test]
    fn variables_cannot_add_headers() {
        let d = &super::super::parse("GET a\nX: {{v}}").requests[0].draft;
        let scope = Scope(vec![vec![("v".into(), "1\r\nY: 2".into())]]);
        assert_eq!(
            prepare(d, &scope, None).unwrap().headers,
            [("X".into(), "1  Y: 2".into())]
        );
    }

    #[test]
    fn files_become_the_body() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.bin"), b"\0\xFF").unwrap();
        fs::write(dir.path().join("b.txt"), "{{v}}").unwrap();
        let scope = Scope(vec![vec![("v".into(), "ş".into())]]);
        let get = |t: &str, k: &str| body(t, k, &scope, Some(dir.path()));
        assert_eq!(get("< ./a.bin", "").unwrap(), b"\0\xFF");
        assert_eq!(get("<@ b.txt", "").unwrap(), "ş".as_bytes());
        assert_eq!(get("<a>{{v}}</a>", "").unwrap(), "<a>ş</a>".as_bytes());
        assert_eq!(
            get("--x\n\n< b.txt\n--x--", "multipart/form-data; boundary=x").unwrap(),
            b"--x\r\n\r\n{{v}}\r\n--x--\r\n"
        );
        assert!(matches!(get("< yok", ""), Err(Failure::File(_))));
    }

    #[test]
    fn responses_are_split() {
        let raw = |t: &str| t.as_bytes().to_vec();
        let r = split(raw("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 302 Found\r\nLocation: /\r\n\r\nHTTP/2 200 \r\nA: b:c\r\n\r\nHTTP/x"), 1).unwrap();
        assert_eq!(
            (r.status, r.reason.as_str(), r.body.as_slice()),
            (200, "", &b"HTTP/x"[..])
        );
        assert_eq!(r.headers, [("A".into(), "b:c".into())]);
        let r = split(raw("HTTP/1.1 302 Found\r\n\r\n"), 0).unwrap();
        assert_eq!((r.status, r.size), (302, 0));
        assert!(split(raw("x"), 0).is_none());
        let r = Response {
            headers: vec![(
                "content-type".into(),
                "text/plain; charset=\"windows-1254\"".into(),
            )],
            body: vec![0xFE],
            ..Default::default()
        };
        assert_eq!(r.text(), "ş");
    }
}
