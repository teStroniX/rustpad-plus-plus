//! `sh` ile çalıştırma.
use super::{FINISHED, Plan, Tool};
use crate::platform::{detach, search_path};
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const PYTHON: &[Tool] = &[("python3", &[]), ("python", &[])];
pub const BATCH: bool = false;
pub const PROGRAM: &str = "\"$RP_PROGRAM\"";
pub const FILE: &str = "\"$RP_FILE\"";
pub const OUT: &str = "\"$RP_OUT\"";

/// Toplu iş dosyaları yalnızca Windows'ta çalışır.
pub fn batch() -> Option<(PathBuf, &'static str)> {
    None
}

/// Komutun ayrı `sh` içinde çalışması, yazım hatasının ya da `exit`in sonucu yutmasını önler.
/// Ctrl+C programı durdurur, bekleyen kabuğu durdurmaz.
const SCRIPT: &str = r#"trap : INT
/bin/sh -c "$RP_LINE"
RP_CODE=$?
printf '\n%s %s\n%s\n' "$RP_DONE" "$RP_CODE" "$RP_CLOSE"
printf '\033]0;%s\007' "$RP_TITLE"
stty -icanon -echo 2>/dev/null
dd bs=1 count=1 >/dev/null 2>&1
stty sane 2>/dev/null
exit "$RP_CODE""#;

/// Yer tutucular, içinde bulundukları tırnağa göre açılır; yoldaki boşluk ve `$` her durumda
/// olduğu gibi kalır.
pub fn custom_line(command: &str) -> String {
    let command = command.trim().replace(['\r', '\n'], " ");
    let marks = [
        ("{file}", "${RP_FILE}"),
        ("{dir}", "${RP_DIR}"),
        ("{name}", "${RP_NAME}"),
    ];
    let mut out = String::new();
    let mut quote = None;
    let mut found = false;
    let mut rest = command.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some((mark, var)) = marks.iter().find(|m| rest.starts_with(m.0)) {
            found = true;
            out += &match quote {
                None => format!("\"{var}\""),
                Some('"') => (*var).to_owned(),
                _ => format!("'\"{var}\"'"),
            };
            rest = &rest[mark.len()..];
            continue;
        }
        let mut len = c.len_utf8();
        match (c, quote) {
            ('\\', None | Some('"')) => len += rest[len..].chars().next().map_or(0, char::len_utf8),
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            _ => {}
        }
        out += &rest[..len];
        rest = &rest[len..];
    }
    if !found {
        out += " \"${RP_FILE}\"";
    }
    out
}

/// Programı yalnızca `PATH` içinde arar; belgenin klasöründeki aynı adlı dosya çalışmaz.
pub fn find(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| is_program(p))
}

pub fn is_program(p: &Path) -> bool {
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn variables(p: &Plan, done: &str, close: &str) -> Vec<(&'static str, OsString)> {
    vec![
        ("RP_LINE", (&p.line).into()),
        ("RP_PROGRAM", p.program.clone().into()),
        ("RP_FILE", p.file.clone().into()),
        ("RP_OUT", p.out.clone().into()),
        ("RP_DIR", p.dir.clone().into()),
        ("RP_NAME", p.file.file_stem().unwrap_or_default().into()),
        ("RP_DONE", done.into()),
        ("RP_CLOSE", close.into()),
        ("RP_TITLE", FINISHED.into()),
        ("PATH", search_path()),
    ]
}

/// Uygulama içi terminalde çalışacak süreç ve ortam değişkenleri. Tarayıcıda açılan ya da yolu
/// Unicode olmayan dosya için `None`.
pub fn inside(p: &Plan, done: &str, close: &str) -> Option<(crate::terminal::Plan, Vec<(String, String)>)> {
    if p.browser {
        return None;
    }
    let pair = |(k, v): (&str, OsString)| Some((k.to_owned(), v.into_string().ok()?));
    let env = variables(p, done, close).into_iter().map(pair);
    let plan = crate::terminal::Plan {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), SCRIPT.into()],
        dir: p.dir.clone(),
    };
    Some((plan, env.collect::<Option<_>>()?))
}

/// Kabuğun tek sözcük olarak okuyacağı yazım.
fn quoted(text: &OsStr) -> Vec<u8> {
    let mut out = vec![b'\''];
    for &b in text.as_bytes() {
        if b == b'\'' {
            out.extend(b"'\\''");
        } else {
            out.push(b);
        }
    }
    out.push(b'\'');
    out
}

/// Terminal uygulaması ortamımızı devralmayabilir; değerler betiğin içine yazılır. Betik kendini
/// siler.
fn script(p: &Plan, done: &str, close: &str) -> OsString {
    let mut s = b"#!/bin/sh\nrm -f -- \"$0\"\n".to_vec();
    for (name, value) in variables(p, done, close) {
        s.extend(format!("export {name}=").as_bytes());
        s.extend(quoted(&value));
        s.push(b'\n');
    }
    s.extend(b"cd \"$RP_DIR\" || exit\n");
    s.extend(SCRIPT.as_bytes());
    s.push(b'\n');
    OsString::from_vec(s)
}

/// Pencere, program bitince çıkış kodunu gösterip bir tuş bekler.
pub fn launch(p: &Plan, done: &str, close: &str) -> io::Result<()> {
    if p.browser {
        return crate::platform::open_default(&p.file);
    }
    let file = write_script(&script(p, done, close))?;
    let started = crate::terminal::window(&[file.as_os_str()], &p.dir, &search_path())
        .ok_or_else(|| io::Error::other("no terminal application found"))
        .and_then(|plan| {
            detach(
                std::process::Command::new(plan.program)
                    .args(plan.args)
                    .current_dir(plan.dir),
            )
        });
    if started.is_err() {
        let _ = std::fs::remove_file(file);
    }
    started
}

/// Başkasının önceden koyduğu dosya kullanılmaz; içeriği yalnızca kullanıcı okuyabilir.
fn write_script(text: &OsStr) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = std::process::id();
    let time = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    // macOS, `.command` uzantılı dosyayı Terminal'de çalıştırır.
    let path = std::env::temp_dir().join(format!("rustpad-{id}-{time}-{n}.command"));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&path)?
        .write_all(text.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::super::{Refused, custom, plan, write_temp};
    use super::*;
    use std::process::{Command, Stdio};

    fn output(p: &Plan) -> (String, Option<i32>) {
        let (plan, env) = inside(p, "done", "close").unwrap();
        let out = Command::new(plan.program)
            .args(plan.args)
            .envs(env)
            .current_dir(plan.dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            out.status.code(),
        )
    }

    /// Komut sayılabilecek karakterler taşıyan yollar gerçekten çalışır.
    #[test]
    fn awkward_paths_really_run() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("ş & $HOME `x` 'a' \"b\" (1)");
        std::fs::create_dir(&at).unwrap();
        let file = at.join("a & b's.sh");
        std::fs::write(&file, "echo \"tamam $0\"; exit 7").unwrap();
        let p = plan("Shell (Bash)", &file, &at, &search_path()).unwrap();
        let (text, code) = output(&p);
        assert!(text.starts_with(&format!("tamam {}\n", file.display())), "{text}");
        assert!(
            text.contains("\ndone 7\nclose\n") && text.contains(FINISHED),
            "{text}"
        );
        assert_eq!(code, Some(7));
        // Pencere için yazılan betik de aynı sonucu verir ve kendini siler.
        let s = write_script(&script(&p, "done", "close")).unwrap();
        let out = Command::new(&s).stdin(Stdio::null()).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), text);
        assert!(!s.exists());
    }

    #[test]
    fn custom_commands_really_run() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("a  $b");
        std::fs::create_dir(&at).unwrap();
        let file = at.join("c  d.txt");
        std::fs::write(&file, "satir").unwrap();
        let (f, d) = (file.display().to_string(), at.display().to_string());
        for (command, want) in [
            ("cat", "satir".to_owned()),
            ("echo {file}", f.clone()),
            ("echo \"<{file}>\" '<{name}>'", format!("<{f}> <c  d>")),
            ("echo --in={dir}/x", format!("--in={d}/x")),
            ("echo \\\"{name}", "\"c  d".into()),
            ("echo $((1+1)) # {file}", "2".into()),
        ] {
            let (text, code) = output(&custom(command, &file));
            assert_eq!(text.split("\ndone").next().unwrap().trim_end(), want, "{command}");
            assert_eq!(code, Some(0), "{command}");
        }
        // Yazım hatası da sonucun gösterilmesini engellemez.
        let (text, code) = output(&custom("echo \"{file}", &file));
        assert!(text.contains("done") && code != Some(0), "{text}");
    }

    #[test]
    fn programs_need_the_executable_bit() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("python3");
        std::fs::write(&p, "").unwrap();
        assert_eq!(find("python3", dir.path().as_os_str()), None);
        std::fs::set_permissions(&p, PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(find("python3", dir.path().as_os_str()), Some(p));
        assert_eq!(find("python3", OsStr::new(".:x")), None);
    }

    #[test]
    fn batch_files_are_refused_and_c_is_compiled() {
        let dir = tempfile::tempdir().unwrap();
        let path = search_path();
        let bat = dir.path().join("a.bat");
        assert_eq!(plan("Batch", &bat, dir.path(), &path), Err(Refused::Language));
        if find("gcc", &path).or_else(|| find("clang", &path)).is_none() {
            return;
        }
        let text = "#include <stdio.h>\nint main() { puts(\"tamam\"); return 3; }";
        let c = write_temp(dir.path(), "New 1", "c", text.as_bytes()).unwrap();
        let (text, code) = output(&plan("C", &c, dir.path(), &path).unwrap());
        assert!(text.starts_with("tamam\n"), "{text}");
        assert_eq!(code, Some(3));
    }
}
