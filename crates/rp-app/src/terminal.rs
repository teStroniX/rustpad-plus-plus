//! Seçilen klasörde terminal penceresi açar.
use crate::run::{find, system};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Terminal {
    /// Kurulu olanların ilki.
    #[default]
    Auto,
    /// Windows Terminal.
    #[serde(rename = "windows-terminal")]
    Tabs,
    PowerShell7,
    PowerShell,
    CommandPrompt,
    GitBash,
    /// Kullanıcının yazdığı komut.
    Custom,
}

/// Terminalin açılacağı klasör.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartIn {
    /// Etkin dosyanın klasörü.
    #[default]
    File,
    /// Klasör panelinde açık olan klasör.
    Folder,
}

/// `Auto` bu sırayla arar.
pub const KNOWN: [(Terminal, &str); 5] = [
    (Terminal::Tabs, "Windows Terminal"),
    (Terminal::PowerShell7, "PowerShell 7"),
    (Terminal::PowerShell, "Windows PowerShell"),
    (Terminal::CommandPrompt, "Command Prompt (cmd)"),
    (Terminal::GitBash, "Git Bash"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub program: PathBuf,
    /// Programa olduğu gibi verilir.
    pub args: String,
    pub dir: PathBuf,
}

impl Terminal {
    fn program(self, path: &OsStr) -> Option<PathBuf> {
        let there = |p: PathBuf| p.is_file().then_some(p);
        match self {
            Self::Auto => KNOWN.iter().find_map(|k| k.0.program(path)),
            Self::Tabs => find("wt", path),
            Self::PowerShell7 => find("pwsh", path),
            Self::PowerShell => there(system("WindowsPowerShell\\v1.0\\powershell.exe")),
            Self::CommandPrompt => there(system("cmd.exe")),
            Self::GitBash => {
                let git = find("git", path)?;
                // `git.exe`, kurulumun `cmd`, `bin` veya `mingw64\bin` klasöründedir.
                git.ancestors()
                    .skip(2)
                    .take(2)
                    .find_map(|d| there(d.join("git-bash.exe")))
            }
            Self::Custom => None,
        }
    }
}

/// Bu bilgisayarda kurulu olanlar.
pub fn installed(path: &OsStr) -> Vec<(Terminal, &'static str)> {
    KNOWN
        .into_iter()
        .filter(|k| k.0.program(path).is_some())
        .collect()
}

/// `Auto` seçiminin açacağı terminalin adı. Windows Terminal uygulama içinde açılamaz.
pub fn automatic(inside: bool, path: &OsStr) -> &'static str {
    let all = installed(path);
    let first = all.iter().find(|k| !inside || k.0 != Terminal::Tabs);
    first.map_or("cmd", |k| k.1)
}

/// Uygulama içinde çalışacak kabuk ve adı. Hep kendi penceresini açan terminal için `None`.
pub fn plan_inside(
    kind: Terminal,
    command: &str,
    dir: &Path,
    path: &OsStr,
) -> Option<Result<(Plan, String), String>> {
    let kind = match kind {
        Terminal::Tabs => return None,
        Terminal::Auto => {
            let name = automatic(true, path);
            KNOWN
                .iter()
                .find(|k| k.1 == name)
                .map_or(Terminal::CommandPrompt, |k| k.0)
        }
        k => k,
    };
    let plan = if kind == Terminal::GitBash {
        // `git-bash.exe` kendi penceresini açar.
        find("bash", path)
            .ok_or_else(|| "Git Bash".to_owned())
            .map(|program| Plan {
                program,
                args: "--login -i".into(),
                dir: dir.to_path_buf(),
            })
    } else {
        plan(kind, command, dir, path)
    };
    Some(plan.map(|p| {
        let own = || {
            p.program
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let name = match kind {
            Terminal::PowerShell => "PowerShell".into(),
            Terminal::CommandPrompt => "cmd".into(),
            k => KNOWN
                .iter()
                .find(|n| n.0 == k)
                .map_or_else(own, |n| n.1.to_owned()),
        };
        (p, name)
    }))
}

/// Bulunamazsa eksik programın adı döner.
pub fn plan(kind: Terminal, command: &str, dir: &Path, path: &OsStr) -> Result<Plan, String> {
    if kind == Terminal::Custom {
        return custom(command, dir, path);
    }
    let name = || {
        KNOWN
            .iter()
            .find(|k| k.0 == kind)
            .map_or("cmd", |k| k.1)
            .to_owned()
    };
    let program = kind.program(path).ok_or_else(name)?;
    // Windows Terminal kendi ayarındaki klasörü kullanır; yol yazılsaydı içindeki `;` komut
    // ayırıcı sayılırdı.
    let tabbed = program
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("wt.exe"));
    Ok(Plan {
        program,
        args: if tabbed { "-d .".into() } else { String::new() },
        dir: dir.to_path_buf(),
    })
}

/// `program değişkenler`; `{dir}` yerine tırnaklı klasör geçer. Kabuk araya girmediği için yoldaki
/// `&` gibi karakterlerin özel anlamı yoktur.
fn custom(command: &str, dir: &Path, path: &OsStr) -> Result<Plan, String> {
    let command = command.trim();
    let (name, rest) = split(command);
    let named = Path::new(name);
    let program = if named.is_absolute() {
        named.is_file().then(|| named.to_path_buf())
    } else if name.is_empty() || name.contains(['\\', '/', ':']) {
        None
    } else {
        let bare = name.len().saturating_sub(4);
        let bare = name
            .get(bare..)
            .filter(|e| e.eq_ignore_ascii_case(".exe"))
            .map_or(name, |_| &name[..bare]);
        find(bare, path)
    };
    let exe = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let program = program.filter(exe).ok_or_else(|| name.to_owned())?;
    let mut quoted = dir.to_string_lossy().into_owned();
    // Sondaki `\`, kapanış tırnağını etkisiz bırakırdı (`C:\`).
    if quoted.ends_with('\\') {
        quoted.push('\\');
    }
    let quoted = format!("\"{quoted}\"");
    Ok(Plan {
        program,
        args: rest.replace("\"{dir}\"", "{dir}").replace("{dir}", &quoted),
        dir: dir.to_path_buf(),
    })
}

/// Program ve değişkenleri. Tırnaksız yazılmış `C:\Program Files\x.exe -a` da tanınır.
fn split(command: &str) -> (&str, &str) {
    if let Some(rest) = command.strip_prefix('"') {
        let (name, args) = rest.split_once('"').unwrap_or((rest, ""));
        return (name, args.trim());
    }
    if Path::new(command).is_absolute() {
        let lower = command.to_ascii_lowercase();
        let ends = lower.match_indices(".exe").map(|(i, _)| i + 4);
        for end in ends {
            let rest = &command[end..];
            if rest.is_empty() || rest.starts_with(' ') {
                return (&command[..end], rest.trim());
            }
        }
    }
    let (name, args) = command.split_once(' ').unwrap_or((command, ""));
    (name, args.trim())
}

#[cfg(windows)]
pub fn launch(p: &Plan) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const NEW_CONSOLE: u32 = 0x10;
    let mut c = std::process::Command::new(&p.program);
    if !p.args.is_empty() {
        c.raw_arg(&p.args);
    }
    c.current_dir(&p.dir)
        .creation_flags(NEW_CONSOLE)
        .spawn()
        .map(drop)
}

#[cfg(not(windows))]
pub fn launch(_: &Plan) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(root: &Path, name: &str) -> PathBuf {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
        p
    }

    #[test]
    fn finds_what_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        make(root, "Git/cmd/git.exe");
        make(root, "Git/mingw64/bin/git.exe");
        let bash = make(root, "Git/git-bash.exe");
        let wt = make(root, "WindowsApps/wt.exe");
        let path = |names: &[&str]| std::env::join_paths(names.iter().map(|n| root.join(n))).unwrap();
        for git in ["Git/cmd", "Git/mingw64/bin"] {
            let p = plan(Terminal::GitBash, "", root, &path(&[git])).unwrap();
            assert_eq!((p.program, p.args.as_str()), (bash.clone(), ""));
        }
        let p = plan(Terminal::Auto, "", root, &path(&["WindowsApps"])).unwrap();
        assert_eq!((p.program, p.args.as_str(), p.dir.as_path()), (wt, "-d .", root));
        // Windows ile gelenler her zaman vardır.
        let none = OsStr::new("");
        let kinds: Vec<_> = installed(none).iter().map(|k| k.0).collect();
        assert_eq!(kinds, [Terminal::PowerShell, Terminal::CommandPrompt]);
        assert_eq!(
            plan(Terminal::PowerShell7, "", root, none),
            Err("PowerShell 7".into())
        );
    }

    #[test]
    fn custom_command_keeps_paths_whole() {
        let dir = tempfile::tempdir().unwrap();
        let exe = make(dir.path(), "my tools/term.exe");
        let path = exe.parent().unwrap().as_os_str();
        let at = Path::new("D:\\a & b;c");
        let full = exe.display();
        for (command, args) in [
            ("term".to_owned(), ""),
            ("term.EXE --cd {dir}".into(), "--cd \"D:\\a & b;c\""),
            (
                format!("\"{full}\" --cd=\"{{dir}}\" -x"),
                "--cd=\"D:\\a & b;c\" -x",
            ),
            (format!("{full} -x"), "-x"),
        ] {
            let p = plan(Terminal::Custom, &command, at, path).unwrap();
            assert_eq!((p.program, p.args.as_str()), (exe.clone(), args), "{command}");
        }
        let p = plan(Terminal::Custom, "term {dir}", Path::new("C:\\"), path).unwrap();
        assert_eq!(p.args, "\"C:\\\\\"");
        for bad in ["", "nope -x", "..\\term", "\"", "ü"] {
            assert!(plan(Terminal::Custom, bad, at, path).is_err(), "{bad}");
        }
    }

    /// Gerçek `cmd`, istenen klasörde açılır.
    #[test]
    #[cfg(windows)]
    fn starts_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("a & b;c ş");
        std::fs::create_dir(&at).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let mut p = plan(Terminal::CommandPrompt, "", &at, &path).unwrap();
        p.args = "/d /c echo x>here.txt".into();
        launch(&p).unwrap();
        for _ in 0..200 {
            if at.join("here.txt").exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("terminal did not start in the folder");
    }
}
