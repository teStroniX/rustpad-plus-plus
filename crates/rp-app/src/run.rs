//! Açık dosyayı kendi diline göre ayrı bir konsol penceresinde çalıştırır.
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

/// Program adı ve dosyadan önceki değişkenleri.
type Tool = (&'static str, &'static [&'static str]);

enum How {
    /// Bulunan ilk program dosyayı doğrudan çalıştırır.
    Script(&'static [Tool]),
    /// Önce derlenir, sonra çıkan program çalışır.
    Compile(&'static [&'static str]),
    Batch,
    /// Varsayılan tarayıcıda açılır.
    Browser,
}

/// Dil adı, kaydedilmemiş belge için uzantı ve çalıştırma yolu.
const LANGUAGES: &[(&str, &str, How)] = &[
    (
        "Python",
        "py",
        How::Script(&[("py", &[]), ("python", &[]), ("python3", &[])]),
    ),
    (
        "JavaScript",
        "js",
        How::Script(&[("node", &[]), ("deno", &["run"]), ("bun", &["run"])]),
    ),
    (
        "TypeScript",
        "ts",
        How::Script(&[
            ("deno", &["run"]),
            ("bun", &["run"]),
            ("tsx", &[]),
            ("ts-node", &[]),
            ("node", &["--experimental-strip-types"]),
        ]),
    ),
    // İnternetten inen imzasız betikler engelli kalır.
    (
        "PowerShell",
        "ps1",
        How::Script(&[
            ("pwsh", &["-ExecutionPolicy", "RemoteSigned", "-File"]),
            ("powershell", &["-ExecutionPolicy", "RemoteSigned", "-File"]),
        ]),
    ),
    ("Batch", "bat", How::Batch),
    ("Shell (Bash)", "sh", How::Script(&[("bash", &[])])),
    ("Ruby", "rb", How::Script(&[("ruby", &[])])),
    ("PHP", "php", How::Script(&[("php", &[])])),
    ("Perl", "pl", How::Script(&[("perl", &[])])),
    ("Lua", "lua", How::Script(&[("lua", &[])])),
    ("R", "r", How::Script(&[("Rscript", &[])])),
    ("Julia", "jl", How::Script(&[("julia", &[])])),
    ("Dart", "dart", How::Script(&[("dart", &["run"])])),
    ("Go", "go", How::Script(&[("go", &["run"])])),
    ("Java", "java", How::Script(&[("java", &[])])),
    ("C#", "cs", How::Script(&[("dotnet", &["run"])])),
    ("Rust", "rs", How::Compile(&["rustc"])),
    ("C", "c", How::Compile(&["gcc", "clang"])),
    ("C++", "cpp", How::Compile(&["g++", "clang++"])),
    ("HTML", "html", How::Browser),
];

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Bu dil çalıştırılamaz.
    Language,
    /// Gereken programların hiçbiri bulunamadı.
    Missing(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// `cmd` satırı. Yollar içine yazılmaz, `!DEĞİŞKEN!` ile geçer; adlardaki `&`, `%`, `^`
    /// gibi karakterler böylece komut sayılmaz.
    line: String,
    program: PathBuf,
    file: PathBuf,
    out: PathBuf,
    dir: PathBuf,
    browser: bool,
}

/// Kaydedilmemiş belgenin geçici dosyası için uzantı.
pub fn extension(language: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.0 == language).map(|l| l.1)
}

/// `temp`: derlenen programın konacağı klasör; `path`: `PATH` değişkeni.
pub fn plan(language: &str, file: &Path, temp: &Path, path: &OsStr) -> Result<Plan, Refused> {
    let (_, _, how) = LANGUAGES
        .iter()
        .find(|l| l.0 == language)
        .ok_or(Refused::Language)?;
    let mut p = Plan {
        line: String::new(),
        program: PathBuf::new(),
        file: file.to_path_buf(),
        out: PathBuf::new(),
        dir: file.parent().unwrap_or(file).to_path_buf(),
        browser: false,
    };
    // Projenin parçası olan dosya tek başına derlenemez; proje çalıştırılır.
    let project = match language {
        "Rust" => above(file, |n| n == "Cargo.toml").map(|dir| (dir, "cargo", "run")),
        "Go" => above(file, |n| n == "go.mod").map(|_| (p.dir.clone(), "go", "run .")),
        "C#" => above(file, |n| n.ends_with(".csproj")).map(|dir| (dir, "dotnet", "run")),
        _ => None,
    };
    if let Some((dir, name, args)) = project {
        p.program = find(name, path).ok_or_else(|| Refused::Missing(name.into()))?;
        p.line = format!("\"!RP_PROGRAM!\" {args}");
        p.dir = dir;
        return Ok(p);
    }
    let missing = |names: Vec<&str>| Refused::Missing(names.join(", "));
    match how {
        How::Script(tools) => {
            let found = tools.iter().find_map(|(n, args)| Some((find(n, path)?, args)));
            let (program, args) = found.ok_or_else(|| missing(tools.iter().map(|t| t.0).collect()))?;
            p.program = program;
            let args: String = args.iter().map(|a| format!("{a} ")).collect();
            p.line = format!("\"!RP_PROGRAM!\" {args}\"!RP_FILE!\"");
        }
        How::Compile(names) => {
            let found = names.iter().find_map(|n| find(n, path));
            p.program = found.ok_or_else(|| missing(names.to_vec()))?;
            let stem = file.file_stem().unwrap_or(OsStr::new("program"));
            p.out = temp.join(stem).with_added_extension("exe");
            p.line = "\"!RP_PROGRAM!\" \"!RP_FILE!\" -o \"!RP_OUT!\" && \"!RP_OUT!\"".into();
        }
        // Ayrı `cmd`: dıştakinin `!` genişletmesi betiğin içeriğini bozmasın.
        How::Batch => {
            p.program = system("cmd.exe");
            p.line = "\"!RP_PROGRAM!\" /d /s /c \"\"!RP_FILE!\"\"".into();
        }
        How::Browser => p.browser = true,
    }
    Ok(p)
}

/// Dosyanın üstündeki, içinde aranan adda dosya bulunan en yakın klasör.
fn above(file: &Path, wanted: impl Fn(&str) -> bool) -> Option<PathBuf> {
    file.ancestors().skip(1).find_map(|dir| {
        let mut names = std::fs::read_dir(dir).ok()?.flatten();
        names
            .any(|e| e.file_name().to_str().is_some_and(&wanted))
            .then(|| dir.to_path_buf())
    })
}

fn system(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32").join(name)
}

/// Programı yalnızca `PATH` içinde arar; belgenin klasöründeki aynı adlı dosya çalışmaz.
fn find(name: &str, path: &OsStr) -> Option<PathBuf> {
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
#[cfg(windows)]
pub fn launch(p: &Plan, done: &str, close: &str) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const NEW_CONSOLE: u32 = 0x10;
    if p.browser {
        let mut arg = OsString::from("\"");
        arg.push(&p.file);
        arg.push("\"");
        let mut c = std::process::Command::new("explorer.exe");
        return c.raw_arg(arg).spawn().map(drop);
    }
    let line = format!(
        "title !RP_FILE!& {} & set RP_CODE=!ERRORLEVEL!& echo.& echo !RP_DONE! !RP_CODE!& echo !RP_CLOSE!& pause >nul",
        p.line
    );
    let mut c = shell(p, &line);
    c.env("RP_DONE", done).env("RP_CLOSE", close);
    c.creation_flags(NEW_CONSOLE).spawn().map(drop)
}

#[cfg(not(windows))]
pub fn launch(_: &Plan, _: &str, _: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
fn shell(p: &Plan, line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(system("cmd.exe"));
    c.raw_arg(format!("/d /s /v:on /c \"{line}\""))
        .current_dir(&p.dir)
        .env("RP_PROGRAM", &p.program)
        .env("RP_FILE", &p.file)
        .env("RP_OUT", &p.out);
    c
}

/// Kaydedilmemiş belgeyi çalıştırılabilsin diye geçici dosyaya yazar.
pub fn write_temp(temp: &Path, name: &str, ext: &str, text: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(temp)?;
    let safe = |c: char| if c.is_alphanumeric() { c } else { '_' };
    let name: String = name.chars().map(safe).collect();
    let path = temp.join(name).with_added_extension(ext);
    // Windows PowerShell, imzasız UTF-8'i eski kod sayfasıyla okur.
    let bom: &[u8] = if ext == "ps1" { b"\xEF\xBB\xBF" } else { b"" };
    std::fs::write(&path, [bom, text].concat())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> OsString {
        std::env::var_os("PATH").unwrap()
    }

    #[test]
    fn languages_exist() {
        for (name, ext, _) in LANGUAGES {
            assert!(rp_syntax::languages().iter().any(|l| l.name == *name), "{name}");
            assert_eq!(extension(name), Some(*ext));
        }
        let file = Path::new("C:\\x\\a.json");
        assert_eq!(plan("JSON", file, file, &path()), Err(Refused::Language));
        let none = plan("Python", file, file, OsStr::new(""));
        assert_eq!(none, Err(Refused::Missing("py, python, python3".into())));
    }

    #[test]
    fn programs_come_from_path_only() {
        let dir = tempfile::tempdir().unwrap();
        let make = |p: &str| {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "").unwrap();
            p
        };
        let store = make("WindowsApps/python.exe");
        let real = make("py/python.exe");
        make("System32/bash.exe");
        make("Git/cmd/git.exe");
        let bash = make("Git/bin/bash.exe");
        let path = |names: &[&str]| std::env::join_paths(names.iter().map(|n| dir.path().join(n))).unwrap();
        assert_eq!(find("python", &path(&["WindowsApps", "py"])), Some(real));
        assert_eq!(find("python", &path(&["WindowsApps"])), Some(store));
        assert_eq!(find("bash", &path(&["System32", "Git/cmd"])), Some(bash));
        assert_eq!(find("bash", &path(&["System32"])), None);
        assert_eq!(find("python", OsStr::new(".;py")), None);
    }

    #[test]
    fn project_files_run_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(dir.path().join("cargo.exe"), "").unwrap();
        std::fs::write(dir.path().join("rustc.exe"), "").unwrap();
        let file = src.join("main.rs");
        let make = || plan("Rust", &file, dir.path(), dir.path().as_os_str()).unwrap();
        assert!(make().line.contains("&& \"!RP_OUT!\""));
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        let p = make();
        assert_eq!(
            (p.line.as_str(), p.dir.as_path()),
            ("\"!RP_PROGRAM!\" run", dir.path())
        );
    }

    /// Komut sayılabilecek karakterler taşıyan yollar gerçekten çalışır.
    #[cfg(windows)]
    #[test]
    fn awkward_paths_really_run() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("ş & calc %PATH% !x! ^(1)");
        std::fs::create_dir(&dir).unwrap();
        for (lang, name, text) in [
            ("Batch", "a & b.bat", "@echo tamam! %CD:~-3%\r\n@exit /b 7\r\n"),
            ("PowerShell", "a & b.ps1", "Write-Output \"tamam! (1)\"; exit 7"),
        ] {
            // Toplu iş dosyasının adındaki yüzde içteki `cmd`de genişler; bu sınır kabul edilir.
            let dir = if lang == "Batch" {
                let d = dir.with_file_name("ş & calc !x! ^(1)");
                std::fs::create_dir_all(&d).unwrap();
                d
            } else {
                dir.clone()
            };
            let file = dir.join(name);
            std::fs::write(&file, text).unwrap();
            let p = plan(lang, &file, &dir, &path()).unwrap();
            let out = shell(&p, &format!("{} & exit !ERRORLEVEL!", p.line))
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert_eq!(
                text.trim(),
                "tamam! (1)",
                "{lang}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(out.status.code(), Some(7), "{lang}");
        }
    }

    /// Kurulu dillerin hepsini gerçekten çalıştırır.
    #[cfg(windows)]
    #[test]
    #[ignore = "makinede kurulu programlara bağlı"]
    fn installed_languages() {
        let dir = tempfile::tempdir().unwrap();
        for (lang, text) in [
            ("Python", "print('tamam')"),
            ("JavaScript", "console.log('tamam')"),
            ("TypeScript", "const a: string = 'tamam'; console.log(a)"),
            ("PowerShell", "'tamam'"),
            ("Batch", "@echo tamam"),
            ("Shell (Bash)", "echo tamam | cat"),
            ("Ruby", "puts 'tamam'"),
            ("PHP", "<?php echo 'tamam';"),
            ("Perl", "print 'tamam';"),
            ("Lua", "print('tamam')"),
            ("R", "cat('tamam')"),
            ("Dart", "void main() { print('tamam'); }"),
            (
                "Go",
                "package main\nimport \"fmt\"\nfunc main() { fmt.Println(\"tamam\") }",
            ),
            (
                "Java",
                "class A { public static void main(String[] a) { System.out.println(\"tamam\"); } }",
            ),
            ("C#", "System.Console.WriteLine(\"tamam\");"),
            ("Rust", "fn main() { println!(\"tamam\") }"),
            ("C", "#include <stdio.h>\nint main() { puts(\"tamam\"); }"),
            (
                "C++",
                "#include <iostream>\nint main() { std::cout << \"tamam\"; }",
            ),
        ] {
            let file = write_temp(dir.path(), "Yeni 1", extension(lang).unwrap(), text.as_bytes()).unwrap();
            match plan(lang, &file, dir.path(), &path()) {
                Ok(p) => {
                    let out = shell(&p, &p.line).output().unwrap();
                    let text = String::from_utf8_lossy(&out.stdout);
                    let err: String = String::from_utf8_lossy(&out.stderr).chars().take(300).collect();
                    println!(
                        "{lang}: {:?} {:?} {} {err}",
                        text.trim(),
                        out.status.code(),
                        p.program.display()
                    );
                }
                Err(e) => println!("{lang}: {e:?}"),
            }
        }
    }

    #[test]
    fn temporary_files_have_safe_names() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_temp(&dir.path().join("run"), "Yeni 1", "ps1", b"x").unwrap();
        assert_eq!(p.file_name().unwrap(), "Yeni_1.ps1");
        assert_eq!(std::fs::read(p).unwrap(), b"\xEF\xBB\xBFx");
    }
}
