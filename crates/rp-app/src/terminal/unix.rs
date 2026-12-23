//! macOS ve Linux: kabuklar uygulama içinde çalışır; ayrı pencereyi sistemin terminal uygulaması açar.
use super::{Plan, Terminal};
use crate::run::find;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

pub const KNOWN: [(Terminal, &str); 4] = [
    (Terminal::Zsh, "zsh"),
    (Terminal::Bash, "Bash"),
    (Terminal::Fish, "fish"),
    (Terminal::PowerShell7, "PowerShell 7"),
];

impl Terminal {
    fn program(self, path: &OsStr) -> Option<PathBuf> {
        let name = match self {
            Self::Zsh => "zsh",
            Self::Bash => "bash",
            Self::Fish => "fish",
            Self::PowerShell7 => "pwsh",
            _ => return None,
        };
        find(name, path)
    }
}

/// Bu bilgisayarda kurulu olanlar.
pub fn installed(path: &OsStr) -> Vec<(Terminal, &'static str)> {
    KNOWN
        .into_iter()
        .filter(|k| k.0.program(path).is_some())
        .collect()
}

/// Kullanıcının giriş kabuğu.
fn login_shell(path: &OsStr) -> PathBuf {
    let own = std::env::var_os("SHELL").map(PathBuf::from);
    own.filter(|p| p.is_absolute() && p.is_file())
        .or_else(|| KNOWN.iter().find_map(|k| k.0.program(path)))
        .unwrap_or_else(|| "/bin/sh".into())
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// `Auto` seçiminin açacağı terminalin adı.
pub fn automatic(inside: bool, path: &OsStr) -> String {
    if inside {
        return stem(&login_shell(path));
    }
    window(&[], Path::new("/"), path).map_or_else(
        || "xterm".into(),
        |p| {
            if cfg!(target_os = "macos") {
                "Terminal".into()
            } else {
                stem(&p.program)
            }
        },
    )
}

/// Uygulama içinde çalışacak kabuk ve adı.
pub fn plan_inside(
    kind: Terminal,
    command: &str,
    dir: &Path,
    path: &OsStr,
) -> Option<Result<(Plan, String), String>> {
    Some(shell(kind, command, dir, path).map(|p| {
        let name = stem(&p.program);
        (p, name)
    }))
}

fn shell(kind: Terminal, command: &str, dir: &Path, path: &OsStr) -> Result<Plan, String> {
    let program = match kind {
        Terminal::Custom => return custom(command, dir, path),
        Terminal::Auto => login_shell(path),
        // Başka sistemden taşınan ayar da burada "bulunamadı" olur.
        k => k.program(path).ok_or_else(|| {
            let name = KNOWN.iter().find(|n| n.0 == k).map(|n| n.1.to_owned());
            name.unwrap_or_else(|| format!("{k:?}"))
        })?,
    };
    // macOS terminalleri giriş kabuğu açar; PATH ayarları orada yapılır.
    let login = cfg!(target_os = "macos") && matches!(stem(&program).as_str(), "zsh" | "bash" | "fish");
    Ok(Plan {
        program,
        args: if login { vec!["-l".into()] } else { vec![] },
        dir: dir.to_path_buf(),
    })
}

/// Ayrı pencere. Bulunamazsa eksik programın adı döner.
pub fn plan(kind: Terminal, command: &str, dir: &Path, path: &OsStr) -> Result<Plan, String> {
    let shell = match kind {
        Terminal::Custom => return custom(command, dir, path),
        Terminal::Auto => None,
        k => Some(shell(k, command, dir, path)?.program),
    };
    // macOS'un Terminal uygulaması kabuğu kendi ayarından seçer.
    let shell = shell.filter(|_| !cfg!(target_os = "macos"));
    let argv: Vec<&OsStr> = shell.iter().map(|s| s.as_os_str()).collect();
    window(&argv, dir, path).ok_or_else(|| "xterm".into())
}

/// Komutu (boşsa kabuğu) yeni pencerede açan program.
#[cfg(target_os = "macos")]
pub fn window(argv: &[&OsStr], dir: &Path, _: &OsStr) -> Option<Plan> {
    let what = argv.first().copied().unwrap_or(dir.as_os_str());
    Some(Plan {
        program: "/usr/bin/open".into(),
        args: vec!["-a".into(), "Terminal".into(), what.to_str()?.into()],
        dir: dir.to_path_buf(),
    })
}

/// Terminal uygulamaları ve komuttan önce istedikleri değişkenler.
#[cfg(not(target_os = "macos"))]
const WINDOWS: [(&str, &[&str]); 14] = [
    ("x-terminal-emulator", &["-e"]),
    ("ptyxis", &["--"]),
    ("gnome-terminal", &["--"]),
    ("kgx", &["-e"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("mate-terminal", &["-x"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("ghostty", &["-e"]),
    ("foot", &[]),
    ("wezterm", &["start", "--"]),
    ("urxvt", &["-e"]),
    ("xterm", &["-e"]),
];

/// Komutu (boşsa kabuğu) yeni pencerede açan program.
#[cfg(not(target_os = "macos"))]
pub fn window(argv: &[&OsStr], dir: &Path, path: &OsStr) -> Option<Plan> {
    let (program, before) = WINDOWS.iter().find_map(|(n, a)| Some((find(n, path)?, *a)))?;
    let argv: Vec<String> = argv
        .iter()
        .map(|a| a.to_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    let before = before.iter().filter(|_| !argv.is_empty());
    Some(Plan {
        program,
        args: before
            .map(|a| (*a).to_owned())
            .chain(argv.iter().cloned())
            .collect(),
        dir: dir.to_path_buf(),
    })
}

/// `program değişkenler`; `{dir}` klasörün yolu olur. Kabuk araya girmez; tırnak ve `\` yalnızca
/// sözcükleri ayırır.
fn custom(command: &str, dir: &Path, path: &OsStr) -> Result<Plan, String> {
    let mut words = split(command).into_iter();
    let name = words.next().unwrap_or_default();
    let named = Path::new(&name);
    let program = if named.is_absolute() {
        crate::run::is_program(named).then(|| named.to_path_buf())
    } else if name.is_empty() || name.contains('/') {
        None
    } else {
        find(&name, path)
    };
    let Some(program) = program else {
        return Err(name);
    };
    let at = dir.to_string_lossy();
    Ok(Plan {
        program,
        args: words.map(|w| w.replace("{dir}", &at)).collect(),
        dir: dir.to_path_buf(),
    })
}

fn split(command: &str) -> Vec<String> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            (c, Some(q)) if c == q => quote = None,
            ('"' | '\'', None) => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            ('\\', None | Some('"')) => word.get_or_insert_default().extend(chars.next()),
            (c, None) if c.is_whitespace() => words.extend(word.take()),
            (c, _) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

pub fn launch(p: &Plan) -> io::Result<()> {
    crate::platform::detach(
        std::process::Command::new(&p.program)
            .args(&p.args)
            .current_dir(&p.dir),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn make(root: &Path, name: &str) -> PathBuf {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
        std::fs::set_permissions(&p, PermissionsExt::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn finds_what_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let fish = make(root, "fish");
        make(root, "zsh");
        let path = root.as_os_str();
        let kinds: Vec<_> = installed(path).iter().map(|k| k.0).collect();
        assert_eq!(kinds, [Terminal::Zsh, Terminal::Fish]);
        let (p, name) = plan_inside(Terminal::Fish, "", root, path).unwrap().unwrap();
        assert_eq!((p.program, p.dir.as_path(), name.as_str()), (fish, root, "fish"));
        let lost = |k| plan_inside(k, "", root, path).unwrap().unwrap_err();
        assert_eq!(lost(Terminal::Bash), "Bash");
        assert_eq!(lost(Terminal::CommandPrompt), "CommandPrompt");
        // Kabuk her zaman vardır.
        assert!(
            plan_inside(Terminal::Auto, "", root, OsStr::new(""))
                .unwrap()
                .is_ok()
        );
    }

    #[test]
    fn window_runs_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let app = make(root, "gnome-terminal");
        let path = root.as_os_str();
        let of = |argv: &[&str]| {
            let argv: Vec<&OsStr> = argv.iter().map(OsStr::new).collect();
            window(&argv, root, path).unwrap()
        };
        if cfg!(target_os = "macos") {
            assert_eq!(of(&["/x y"]).args, ["-a", "Terminal", "/x y"]);
            assert_eq!(of(&[]).args[2], root.to_str().unwrap());
        } else {
            assert_eq!(
                (of(&["/x y"]).program, of(&["/x y"]).args),
                (app, vec!["--".into(), "/x y".into()])
            );
            assert!(of(&[]).args.is_empty());
        }
    }

    #[test]
    fn custom_command_keeps_paths_whole() {
        let dir = tempfile::tempdir().unwrap();
        let exe = make(dir.path(), "my tools/term");
        let path = exe.parent().unwrap().as_os_str();
        let at = Path::new("/a & b;c");
        for (command, args) in [
            ("term".to_owned(), vec![]),
            ("term --cd {dir}".into(), vec!["--cd", "/a & b;c"]),
            (
                format!("'{}' --cd=\"{{dir}}\" -x\\ y ''", exe.display()),
                vec!["--cd=/a & b;c", "-x y", ""],
            ),
        ] {
            let p = plan(Terminal::Custom, &command, at, path).unwrap();
            assert_eq!(p.program, exe, "{command}");
            assert_eq!(p.args, args, "{command}");
        }
        for bad in ["", "nope -x", "../term", "\"", "ü"] {
            assert!(plan(Terminal::Custom, bad, at, path).is_err(), "{bad}");
        }
    }
}
