//! `cmd` ile çalıştırma.
use super::{FINISHED, Plan, Tool};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

pub const PYTHON: &[Tool] = &[("py", &[]), ("python", &[]), ("python3", &[])];
pub const BATCH: bool = true;
pub const PROGRAM: &str = "\"!RP_PROGRAM!\"";
pub const FILE: &str = "\"!RP_FILE!\"";
pub const OUT: &str = "\"!RP_OUT!\"";

/// Ayrı `cmd`: dıştakinin `!` genişletmesi betiğin içeriğini bozmasın.
pub fn batch() -> Option<(PathBuf, &'static str)> {
    Some((system("cmd.exe"), "\"!RP_PROGRAM!\" /d /s /c \"\"!RP_FILE!\"\""))
}

pub fn custom_line(command: &str) -> String {
    let mut line = command
        .trim()
        .replace(['\r', '\n'], " ")
        .replace('!', "!RP_BANG!");
    if !["{file}", "{dir}", "{name}"].iter().any(|p| line.contains(p)) {
        line.push_str(" {file}");
    }
    for (mark, var) in [
        ("{file}", "\"!RP_FILE!\""),
        ("{dir}", "\"!RP_DIR!\""),
        ("{name}", "\"!RP_NAME!\""),
    ] {
        line = line.replace(&format!("\"{mark}\""), mark).replace(mark, var);
    }
    // Açık kalan tırnak, sonuç satırını da yutup pencereyi hemen kapatırdı.
    if line.matches('"').count() % 2 == 1 {
        line.push('"');
    }
    line
}

pub fn system(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

/// Programı yalnızca `PATH` içinde arar; belgenin klasöründeki aynı adlı dosya çalışmaz.
pub fn find(name: &str, path: &OsStr) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path).filter(|d| d.is_absolute()).collect();
    let within = |dir: &Path, name: &str| {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|e| dir.join(format!("{name}.{e}")))
            // Mağaza takma adlarında `is_file` hata verebilir.
            .find(|p| p.symlink_metadata().is_ok_and(|m| !m.is_dir()))
    };
    let is_in = |dir: &Path, name: &str| dir.components().any(|c| c.as_os_str().eq_ignore_ascii_case(name));
    if name == "bash" {
        // Windows'un `bash.exe`si WSL'dir ve Windows yollarını tanımaz; Git'inki aranır.
        let git = dirs.iter().find_map(|d| within(d, "git"));
        let beside = git.and_then(|g| within(&g.parent()?.parent()?.join("bin"), name));
        let usable = |d: &&PathBuf| !is_in(d, "System32") && !is_in(d, "WindowsApps");
        return beside.or_else(|| dirs.iter().filter(usable).find_map(|d| within(d, name)));
    }
    // `WindowsApps` içindekiler kurulu olmayan programın mağaza sayfasını açabilir: en son bakılır.
    let (last, first): (Vec<_>, Vec<_>) = dirs.iter().partition(|d| is_in(d, "WindowsApps"));
    first.into_iter().chain(last).find_map(|d| within(d, name))
}

/// Pencere, program bitince çıkış kodunu gösterip bir tuş bekler.
pub fn launch(p: &Plan, done: &str, close: &str) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const NEW_CONSOLE: u32 = 0x10;
    if p.browser {
        return crate::platform::open_default(&p.file);
    }
    let line = whole_line(p, "");
    let mut c = shell(p, &line);
    c.env("RP_DONE", done).env("RP_CLOSE", close);
    c.creation_flags(NEW_CONSOLE).spawn().map(drop)
}

/// Komut, çıkış kodu ve tuş bekleme. `signal`: bitince verilecek pencere başlığı.
fn whole_line(p: &Plan, signal: &str) -> String {
    let signal = if signal.is_empty() {
        String::new()
    } else {
        format!("title {signal}& ")
    };
    format!(
        "title !RP_FILE!& {} & set RP_CODE=!ERRORLEVEL!& echo.& echo !RP_DONE! !RP_CODE!& echo !RP_CLOSE!& {signal}pause >nul",
        p.line
    )
}

fn arguments(line: &str) -> String {
    format!("/d /s /v:on /c \"{line}\"")
}

fn variables(p: &Plan) -> [(&'static str, &OsStr); 7] {
    [
        ("RP_PROGRAM", p.program.as_os_str()),
        ("RP_FILE", p.file.as_os_str()),
        ("RP_OUT", p.out.as_os_str()),
        ("RP_DIR", p.dir.as_os_str()),
        ("RP_NAME", p.file.file_stem().unwrap_or_default()),
        ("RP_BANG", OsStr::new("!")),
        // Belgenin klasöründeki aynı adlı bir program, asıl programın yerine çalışmasın.
        ("NoDefaultCurrentDirectoryInExePath", OsStr::new("1")),
    ]
}

/// Uygulama içi terminalde çalışacak süreç ve ortam değişkenleri. Tarayıcıda açılan ya da yolu
/// Unicode olmayan dosya için `None`.
pub fn inside(p: &Plan, done: &str, close: &str) -> Option<(crate::terminal::Plan, Vec<(String, String)>)> {
    if p.browser {
        return None;
    }
    let pair = |(k, v): (&str, &OsStr)| Some((k.to_owned(), v.to_str()?.to_owned()));
    let mut env: Vec<_> = variables(p).into_iter().map(pair).collect::<Option<_>>()?;
    env.push(("RP_DONE".into(), done.into()));
    env.push(("RP_CLOSE".into(), close.into()));
    let plan = crate::terminal::Plan {
        program: system("cmd.exe"),
        args: vec![arguments(&whole_line(p, FINISHED))],
        dir: p.dir.clone(),
    };
    Some((plan, env))
}

pub fn shell(p: &Plan, line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(system("cmd.exe"));
    c.raw_arg(arguments(line)).current_dir(&p.dir).envs(variables(p));
    c
}
