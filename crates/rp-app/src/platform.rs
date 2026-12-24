//! Sistemden sisteme değişen küçük işler: klasörler, program arama yolu, varsayılan uygulamayla açma.
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Kullanıcı klasörü; bilinmiyorsa kök.
pub fn home() -> PathBuf {
    let (name, root) = if cfg!(windows) {
        ("USERPROFILE", "C:\\")
    } else {
        ("HOME", "/")
    };
    let home = std::env::var_os(name).filter(|h| !h.is_empty());
    home.map_or_else(|| root.into(), PathBuf::from)
}

/// Sistemin `curl` programı; uygulama ağa yalnızca onunla çıkar.
pub fn curl() -> Command {
    // PATH'te öne geçen başka bir program çalışmasın.
    #[cfg(windows)]
    let program = std::env::var_os("SystemRoot").map_or("curl.exe".into(), |r| {
        PathBuf::from(r).join("System32").join("curl.exe")
    });
    #[cfg(not(windows))]
    let program = PathBuf::from("curl");
    let mut c = Command::new(program);
    // Kullanıcının curl ayarları güvenlik seçeneklerini değiştirmesin.
    c.arg("-q");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Programların arandığı `PATH`.
#[cfg(windows)]
pub fn search_path() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

#[cfg(not(windows))]
static SHELL_PATH: std::sync::OnceLock<OsString> = std::sync::OnceLock::new();

/// Masaüstünden açılan uygulama, kabuk ayarlarındaki klasörleri `PATH` içinde görmez (macOS'ta
/// Homebrew bile yoktur); kabuktan öğrenilen yol ve bilinen klasörler eklenir.
#[cfg(not(windows))]
pub fn search_path() -> OsString {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let known = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = vec![];
    let learned = SHELL_PATH.get().cloned().unwrap_or_default();
    let all = std::env::split_paths(&learned)
        .chain(std::env::split_paths(&own))
        .chain(known);
    for d in all {
        if d.is_absolute() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    std::env::join_paths(dirs).unwrap_or(own)
}

/// Kabuğun `PATH` değerini arka planda öğrenir. Terminalden açıldıysa ortam zaten tamdır.
#[cfg(not(windows))]
pub fn learn_path() {
    use std::io::{IsTerminal, Read};
    use std::os::unix::ffi::OsStringExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return;
    }
    std::thread::spawn(move || -> Option<()> {
        const MARK: &str = "__rustpad_path__";
        let shell = std::env::var_os("SHELL").filter(|s| Path::new(s).is_absolute())?;
        let mut child = Command::new(shell)
            .args(["-l", "-i", "-c"])
            // `env`, fish'te listeye dönüşen `$PATH`'i de iki noktalı yazar.
            .arg(format!("echo; echo {MARK}; /usr/bin/env; echo {MARK}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = vec![];
            let _ = out.read_to_end(&mut text);
            let _ = tx.send(text);
        });
        let end = Instant::now() + Duration::from_secs(10);
        let text = rx.recv_timeout(end - Instant::now());
        // Takılan kabuk ayarı süreci sonsuza dek yaşatmasın.
        let _ = child.kill();
        let _ = child.wait();
        let path = path_in(&text.ok()?, MARK.as_bytes())?;
        let _ = SHELL_PATH.set(OsString::from_vec(path));
        Some(())
    });
}

/// `env` çıktısındaki `PATH`; kabuk ayarlarının yazdıkları iki işaretin dışında kalır.
#[cfg(not(windows))]
fn path_in(text: &[u8], mark: &[u8]) -> Option<Vec<u8>> {
    let mut lines = text.split(|&b| b == b'\n').skip_while(|l| *l != mark).skip(1);
    lines
        .by_ref()
        .take_while(|l| *l != mark)
        .find_map(|l| l.strip_prefix(b"PATH="))
        .map(<[u8]>::to_vec)
}

/// Başlatır ve beklemez; biten süreç arkada temizlenir.
#[cfg(not(windows))]
pub fn detach(command: &mut Command) -> io::Result<()> {
    let mut child = command.stdin(std::process::Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Dosyayı sistemin varsayılan uygulamasıyla açar.
pub fn open_default(file: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        explorer(OsString::new(), file)
    }
    #[cfg(target_os = "macos")]
    {
        detach(Command::new("/usr/bin/open").arg(file))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        detach(Command::new("xdg-open").arg(file))
    }
}

/// Dosyayı sistemin dosya yöneticisinde gösterir.
pub fn reveal(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        explorer("/select,".into(), path)
    }
    #[cfg(target_os = "macos")]
    {
        detach(Command::new("/usr/bin/open").arg("-R").arg(path))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // Dosyayı seçili göstermenin her masaüstünde çalışan bir yolu yok.
        detach(Command::new("xdg-open").arg(path.parent().unwrap_or(path)))
    }
}

/// explorer kendi tırnak kuralını kullanır; standart kaçış yolu bozar.
#[cfg(windows)]
fn explorer(mut arg: OsString, path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    arg.push("\"");
    arg.push(path);
    arg.push("\"");
    Command::new("explorer.exe").raw_arg(arg).spawn().map(drop)
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn path_is_read_between_the_marks() {
        let text = b"PATH=/wrong\nwelcome\nMARK\nA=1\nPATH=/a:/b c\nMARK\nPATH=/x\n";
        assert_eq!(path_in(text, b"MARK").unwrap(), b"/a:/b c");
        assert_eq!(path_in(b"PATH=/a\n", b"MARK"), None);
    }

    #[test]
    fn search_path_has_only_whole_folders_once() {
        let path = search_path();
        let dirs: Vec<_> = std::env::split_paths(&path).collect();
        assert!(dirs.contains(&"/usr/bin".into()));
        assert!(dirs.iter().all(|d| d.is_absolute()));
        assert!((1..dirs.len()).all(|i| !dirs[..i].contains(&dirs[i])));
    }
}
