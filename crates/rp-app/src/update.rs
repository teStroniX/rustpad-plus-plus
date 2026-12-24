//! Uygulama güncellemesi: yeni sürümü GitHub'dan öğrenir, onayla indirip kurar.
//!
//! İnternete yalnızca buradan, sistemin `curl` programıyla çıkılır; uygulama sürümünden ve
//! kullanıcıdan hiçbir bilgi gönderilmez. İnen dosya, yayında bildirilen SHA-256 özetiyle
//! doğrulanmadan yerine konmaz. Windows dışında yalnızca haber verilir.
use crate::app::App;
use crate::i18n::T;
use crate::jobs::Msg;
use egui::{Context, ViewportCommand};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LATEST: &str = "https://api.github.com/repos/teStroniX/rustpad-plus-plus/releases/latest";
const DOWNLOADS: &str = "https://github.com/teStroniX/rustpad-plus-plus/releases/download/";
const PAGES: &str = "https://github.com/teStroniX/rustpad-plus-plus/releases/tag/";
/// Yayındaki tek dosyalık Windows sürümü.
const ASSET: &str = "rustpad.exe";
const DAY: u64 = 24 * 60 * 60;
/// Açılışı ağ işiyle yavaşlatmamak için ilk denetim biraz bekler.
const FIRST: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(60 * 60);
const MAX_SIZE: u64 = 300 << 20;
const MAX_NOTES: usize = 20_000;

/// Yeni sürüm, önceki süreç kapanana dek bekler.
pub const AFTER_UPDATE: &str = "--after-update";

/// Pencere kapandıktan sonra başlatılacak program.
static RESTART: Mutex<Option<PathBuf>> = Mutex::new(None);

pub type Version = (u64, u64, u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub page: String,
    /// Bu sistemde kurulabilecek dosya.
    pub asset: Option<Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// `curl` bulunamadı.
    NoTool,
    /// Bağlantı kurulamadı ya da yanıt anlaşılamadı.
    Network(String),
    /// İnen dosya bildirilen özetle uyuşmuyor.
    Mismatch,
    /// Yeni sürüm yerine konamadı.
    Place(String),
}

/// İndirmenin arka planla paylaşılan durumu.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub cancel: AtomicBool,
}

pub enum UpdateMsg {
    Checked(Result<Release, Problem>),
    /// `None`: vazgeçildi.
    Installed(Option<Result<(), Problem>>),
}

type Fetch = dyn Fn(&Asset, &Path, &Progress) -> Result<(), Problem> + Send + Sync;

/// Ağ işleri; testler yerine kendininkini koyar.
#[derive(Clone)]
pub struct Source {
    pub latest: Arc<dyn Fn() -> Result<String, Problem> + Send + Sync>,
    pub fetch: Arc<Fetch>,
}

pub struct Updates {
    pub source: Source,
    /// Değiştirilecek program; bu sistemde kurulum yapılamıyorsa `None`.
    pub exe: Option<PathBuf>,
    pub current: Version,
    /// Penceresi açık.
    pub open: bool,
    pub checking: bool,
    pub found: Option<Release>,
    /// Denetlendi ve daha yenisi yok.
    pub latest: bool,
    pub problem: Option<Problem>,
    pub download: Option<Arc<Progress>>,
    /// Kuruldu; yeniden başlatılınca yeni sürüm açılır.
    pub ready: bool,
    next: Instant,
    restart: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            source: Source::default(),
            exe: cfg!(windows).then(|| std::env::current_exe().ok()).flatten(),
            current: current(),
            open: false,
            checking: false,
            found: None,
            latest: false,
            problem: None,
            download: None,
            ready: false,
            next: Instant::now() + FIRST,
            restart: false,
        }
    }
}

impl Default for Source {
    fn default() -> Self {
        // Testler ağa çıkmaz.
        #[cfg(test)]
        return Self {
            latest: Arc::new(|| Err(Problem::NoTool)),
            fetch: Arc::new(|_, _, _| Err(Problem::NoTool)),
        };
        #[cfg(not(test))]
        Self {
            latest: Arc::new(latest),
            fetch: Arc::new(fetch),
        }
    }
}

fn current() -> Version {
    // Eski sürüm gibi davranıp güncellemeyi denemek için; yayımlanan sürümde yoktur.
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var("RUSTPAD_PRETEND_VERSION")
        .ok()
        .and_then(|v| version(&v))
    {
        return v;
    }
    version(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

/// `v1.2.3` ya da `1.2.3`; deneme sürümleri sayılmaz.
fn version(s: &str) -> Option<Version> {
    let mut parts = s.strip_prefix('v').unwrap_or(s).split('.').map(str::parse);
    let v = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    parts.next().is_none().then_some(v)
}

pub fn version_text(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

/// GitHub'ın yayın yanıtı. Dosya yalnızca bu projenin yayınlarından ve özetiyle kabul edilir.
fn parse(json: &str) -> Option<Release> {
    let raw: RawRelease = serde_json::from_str(json).ok()?;
    let version = version(&raw.tag_name)?;
    let asset = raw.assets.into_iter().find(|a| a.name == ASSET).and_then(|a| {
        let sha256 = a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let ok = sha256.len() == 64
            && sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && a.browser_download_url == format!("{DOWNLOADS}{}/{ASSET}", raw.tag_name)
            && (1..=MAX_SIZE).contains(&a.size);
        ok.then_some(Asset {
            url: a.browser_download_url,
            size: a.size,
            sha256,
        })
    });
    Some(Release {
        version,
        notes: plain(&raw.body.unwrap_or_default()),
        page: format!("{PAGES}{}", raw.tag_name),
        asset,
    })
}

/// Sürüm notlarının Markdown işaretlerini kaldırır.
fn plain(notes: &str) -> String {
    let mut out = String::new();
    for line in notes.lines() {
        let line = line.trim_end();
        let line = line.trim_start_matches('#').trim_start_matches(' ');
        match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(item) => {
                out.push_str("•  ");
                out.push_str(item);
            }
            None => out.push_str(line),
        }
        out.push('\n');
        if out.len() > MAX_NOTES {
            break;
        }
    }
    out.replace("**", "").replace('`', "").trim().to_owned()
}

#[cfg_attr(test, expect(dead_code))]
fn curl() -> Command {
    // PATH'te öne geçen başka bir program çalışmasın.
    #[cfg(windows)]
    let program = std::env::var_os("SystemRoot").map_or("curl.exe".into(), |r| {
        PathBuf::from(r).join("System32").join("curl.exe")
    });
    #[cfg(not(windows))]
    let program = PathBuf::from("curl");
    let mut c = Command::new(program);
    // `-q`: kullanıcının curl ayarları güvenlik seçeneklerini değiştirmesin.
    c.args(["-q", "-sS", "--fail", "--location"]);
    c.args(["--proto", "=https", "--proto-redir", "=https"]);
    c.args(["--connect-timeout", "15", "--user-agent", "rustpad-plus-plus"]);
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn no_curl(e: io::Error) -> Problem {
    match e.kind() {
        io::ErrorKind::NotFound => Problem::NoTool,
        _ => Problem::Network(e.to_string()),
    }
}

fn curl_error(stderr: &[u8]) -> Problem {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().next().unwrap_or_default().trim();
    Problem::Network(line.chars().take(300).collect())
}

#[cfg_attr(test, expect(dead_code))]
fn latest() -> Result<String, Problem> {
    let mut c = curl();
    c.args(["--max-time", "30", "--max-filesize", "2097152"]);
    c.args(["--header", "Accept: application/vnd.github+json", LATEST]);
    let out = c.output().map_err(no_curl)?;
    if !out.status.success() {
        return Err(curl_error(&out.stderr));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg_attr(test, expect(dead_code))]
fn fetch(asset: &Asset, to: &Path, progress: &Progress) -> Result<(), Problem> {
    let mut c = curl();
    // Bir dakika boyunca neredeyse hiç veri gelmezse bırakılır.
    c.args(["--speed-limit", "1000", "--speed-time", "60", "--max-filesize"]);
    c.arg(asset.size.to_string())
        .arg("--output")
        .arg(to)
        .arg(&asset.url);
    let mut child = c.spawn().map_err(no_curl)?;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(no_curl)? {
            break s;
        }
        if progress.cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        let size = fs::metadata(to).map_or(0, |m| m.len());
        progress.done.store(size, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
    };
    if status.success() {
        return Ok(());
    }
    let mut err = vec![];
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_end(&mut err);
    }
    Err(curl_error(&err))
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Programın yanındaki geçici ad: `rustpad.old.exe` gibi.
fn beside(exe: &Path, tag: &str) -> PathBuf {
    let stem = exe.file_stem().unwrap_or(OsStr::new("rustpad"));
    let mut name = stem.to_owned();
    name.push(tag);
    if let Some(e) = exe.extension() {
        name.push(".");
        name.push(e);
    }
    exe.with_file_name(name)
}

/// İndirir, doğrular ve çalışan programın yerine koyar. Vazgeçildiyse `None`.
fn install(source: &Source, asset: &Asset, exe: &Path, progress: &Progress) -> Option<Result<(), Problem>> {
    let new = beside(exe, ".new");
    let result = download(source, asset, &new, progress);
    let cancelled = progress.cancel.load(Ordering::Relaxed);
    let result = match result {
        Ok(()) if !cancelled => swap(exe, &new).map_err(|e| Problem::Place(e.to_string())),
        r => r,
    };
    // Başarıda bu ad zaten kalmamıştır.
    let _ = fs::remove_file(&new);
    (!cancelled).then_some(result)
}

fn download(source: &Source, asset: &Asset, new: &Path, progress: &Progress) -> Result<(), Problem> {
    let place = |e: io::Error| Problem::Place(e.to_string());
    // Klasöre yazılamıyorsa indirmeden önce anlaşılır.
    File::create(new).map_err(place)?;
    (source.fetch)(asset, new, progress)?;
    if progress.cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let size = fs::metadata(new).map_err(place)?.len();
    if size != asset.size || sha256(new).map_err(place)? != asset.sha256 {
        return Err(Problem::Mismatch);
    }
    Ok(())
}

/// Windows çalışan programın silinmesine izin vermez ama adı değiştirilebilir.
fn swap(exe: &Path, new: &Path) -> io::Result<()> {
    let mut old = beside(exe, ".old");
    if old.exists() && fs::remove_file(&old).is_err() {
        // Önceki güncellemeden kalan pencere hâlâ açık.
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        old = beside(exe, &format!(".old-{}", now.map_or(0, |d| d.as_millis())));
    }
    fs::rename(exe, &old)?;
    if let Err(e) = fs::rename(new, exe) {
        // Uygulama programsız kalmasın.
        fs::rename(&old, exe)?;
        return Err(e);
    }
    Ok(())
}

/// Önceki güncellemenin bıraktığı eski programları siler; kullanımda olan sonraki açılışa kalır.
#[cfg(any(windows, test))]
pub fn clean(exe: &Path) {
    let (Some(dir), Some(stem)) = (exe.parent(), exe.file_stem().and_then(OsStr::to_str)) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let tag = name
            .to_str()
            .and_then(|n| n.strip_prefix(stem)?.strip_prefix(".old")?.strip_suffix(".exe"));
        let ours = tag.is_some_and(|t| {
            t.is_empty()
                || t.strip_prefix('-')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        });
        if ours {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Güncellemeden sonra başlatıldıysa önceki süreç kapanana dek bekler.
pub fn wait_for_previous() -> bool {
    if !std::env::args_os().any(|a| a == AFTER_UPDATE) {
        return false;
    }
    // Önceki süreç bitince borunun ucu kapanır.
    let _ = io::stdin().read_to_end(&mut vec![]);
    std::thread::sleep(Duration::from_millis(100));
    true
}

/// Pencere kapandı; istendiyse yeni sürümü başlatır.
pub fn restart() {
    let exe = RESTART.lock().ok().and_then(|mut r| r.take());
    let Some(exe) = exe else { return };
    let mut c = Command::new(exe);
    c.arg(AFTER_UPDATE).stdin(Stdio::piped());
    if let Ok(child) = c.spawn() {
        // Boru, süreç bitene dek açık kalmalı.
        std::mem::forget(child);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl App {
    /// Günde bir denetler. Yeni sürüm biliniyorsa her açılışta yeniden bakılır.
    pub fn sync_updates(&mut self) {
        let u = &mut self.updates;
        if Instant::now() < u.next {
            return;
        }
        u.next = Instant::now() + AGAIN;
        if !self.settings.update_check || u.checking || u.found.is_some() || u.ready {
            return;
        }
        let known = version(&self.state.update_seen).is_some_and(|v| v > u.current);
        // Saat geri alındıysa da denetlenir.
        let fresh = unix_now().checked_sub(self.state.update_checked);
        if known || fresh.is_none_or(|s| s >= DAY) {
            self.check_updates();
        }
    }

    /// Menüden: pencereyi açar ve hemen denetler.
    pub fn open_updates(&mut self) {
        self.updates.open = true;
        let u = &self.updates;
        if u.found.is_none() && !u.ready && !u.checking {
            self.check_updates();
        }
    }

    pub fn check_updates(&mut self) {
        let u = &mut self.updates;
        u.checking = true;
        (u.latest, u.problem) = (false, None);
        let latest = u.source.latest.clone();
        let failed = || Problem::Network(String::new());
        self.jobs.spawn(
            move |_| {
                let release = latest().and_then(|j| parse(&j).ok_or_else(failed));
                Msg::Update(UpdateMsg::Checked(release))
            },
            move || Msg::Update(UpdateMsg::Checked(Err(failed()))),
        );
    }

    pub fn install_update(&mut self) {
        let u = &mut self.updates;
        let asset = u.found.as_ref().and_then(|r| r.asset.clone());
        let (Some(asset), Some(exe), None) = (asset, u.exe.clone(), &u.download) else {
            return;
        };
        let progress = Arc::new(Progress::default());
        u.download = Some(progress.clone());
        u.problem = None;
        let source = u.source.clone();
        self.jobs.spawn(
            move |_| Msg::Update(UpdateMsg::Installed(install(&source, &asset, &exe, &progress))),
            || {
                let e = Problem::Network(String::new());
                Msg::Update(UpdateMsg::Installed(Some(Err(e))))
            },
        );
    }

    pub fn on_update(&mut self, m: UpdateMsg) {
        let u = &mut self.updates;
        match m {
            UpdateMsg::Checked(r) => {
                u.checking = false;
                match r {
                    Ok(r) => {
                        self.state.update_checked = unix_now();
                        self.state.update_seen = version_text(r.version);
                        u.latest = r.version <= u.current;
                        u.found = (!u.latest).then_some(r);
                        self.save_state();
                    }
                    // Kendiliğinden yapılan denetim sessizdir.
                    Err(e) => u.problem = u.open.then_some(e),
                }
            }
            UpdateMsg::Installed(r) => {
                u.download = None;
                match r {
                    Some(Ok(())) => {
                        u.ready = true;
                        // Pencere bu arada kapatıldıysa haber verilir.
                        if !u.open {
                            self.toasts.info(self.lang.t(T::UpdateReady));
                        }
                    }
                    Some(Err(e)) => (u.problem, u.open) = (Some(e), true),
                    None => {}
                }
            }
        }
    }

    /// Olağan çıkış yolundan geçer: kayıtlar sorulur, oturum yazılır.
    pub fn restart_updated(&mut self, ctx: &Context) {
        self.updates.open = false;
        self.updates.restart = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    #[cfg(test)]
    pub fn check_updates_now(&mut self) {
        self.updates.next = Instant::now();
    }

    pub fn cancel_restart(&mut self) {
        self.updates.restart = false;
    }

    /// Pencere kapanıyor.
    pub fn leave_for_update(&self) {
        if let Some(p) = &self.updates.download {
            p.cancel.store(true, Ordering::Relaxed);
        }
        if self.updates.restart
            && let Ok(mut r) = RESTART.lock()
        {
            r.clone_from(&self.updates.exe);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn json(version: &str, content: &[u8]) -> String {
        let sha: String = Sha256::digest(content)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let (size, url) = (content.len(), format!("{DOWNLOADS}v{version}/{ASSET}"));
        let notes = "## Yeni\\r\\n\\r\\n- **Bir** `iki`";
        format!(
            r#"{{"tag_name":"v{version}","body":"{notes}","assets":[
            {{"name":"SHA256SUMS.txt","size":1,"browser_download_url":"https://x"}},
            {{"name":"{ASSET}","size":{size},"digest":"sha256:{sha}","browser_download_url":"{url}"}}]}}"#
        )
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(version("v0.10.0") > version("0.9.12"));
        for bad in ["", "v1", "1.2", "1.2.3.4", "1.2.3-beta", "x.1.2"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(version(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn only_files_of_this_project_with_a_digest_are_accepted() {
        let good = json("9.1.0", b"abc");
        let r = parse(&good).unwrap();
        assert_eq!((r.version, r.notes.as_str()), ((9, 1, 0), "Yeni\n\n•  Bir iki"));
        assert_eq!(r.page, format!("{PAGES}v9.1.0"));
        assert_eq!(r.asset.as_ref().unwrap().size, 3);
        for (from, to) in [
            ("sha256:", "md5:"),
            ("teStroniX", "baskasi"),
            ("https://github.com", "http://github.com"),
            ("\"size\":3", "\"size\":0"),
        ] {
            let r = parse(&good.replace(from, to)).unwrap();
            assert_eq!(r.asset, None, "{to}");
        }
        assert_eq!(parse("{\"message\":\"rate limit\"}"), None);
    }

    fn source(content: &'static [u8]) -> Source {
        Source {
            latest: Arc::new(move || Ok(json("9.0.0", content))),
            fetch: Arc::new(move |_, to, _| {
                fs::write(to, content).map_err(|e| Problem::Place(e.to_string()))
            }),
        }
    }

    #[test]
    fn a_verified_download_replaces_the_program() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("rustpad.exe");
        let asset = parse(&json("9.0.0", b"yeni")).unwrap().asset.unwrap();
        let names = || {
            let mut n: Vec<_> = fs::read_dir(d.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            n.sort();
            n
        };
        fs::write(&exe, "eski").unwrap();
        // Bozuk ya da başka içerik yerine konmaz.
        for bad in [&b"yenj"[..], b"yeni!", b""] {
            let r = install(&source(bad), &asset, &exe, &Progress::default());
            assert_eq!(r, Some(Err(Problem::Mismatch)));
            assert_eq!(fs::read(&exe).unwrap(), b"eski");
        }
        // Vazgeçilince de iz kalmaz.
        let stopped = Progress::default();
        stopped.cancel.store(true, Ordering::Relaxed);
        assert_eq!(install(&source(b"yeni"), &asset, &exe, &stopped), None);
        assert_eq!(names(), ["rustpad.exe"]);
        for _ in 0..2 {
            let r = install(&source(b"yeni"), &asset, &exe, &Progress::default());
            assert_eq!(r, Some(Ok(())));
            assert_eq!(fs::read(&exe).unwrap(), b"yeni");
        }
        assert_eq!(names(), ["rustpad.exe", "rustpad.old.exe"]);
        // Yalnızca güncellemenin bıraktıkları silinir.
        for keep in ["rustpad.old-notlar.exe", "rustpad.older.exe", "x.old.exe"] {
            fs::write(d.path().join(keep), "").unwrap();
        }
        fs::write(d.path().join("rustpad.old-123.exe"), "").unwrap();
        clean(&exe);
        assert_eq!(
            names(),
            [
                "rustpad.exe",
                "rustpad.old-notlar.exe",
                "rustpad.older.exe",
                "x.old.exe"
            ]
        );
    }
}
