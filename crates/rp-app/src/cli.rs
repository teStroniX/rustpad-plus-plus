//! Komut satırı: `dosya`, `dosya:satır[:sütun]`, `-n<satır>`.
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Konumlar 1 tabanlı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTarget {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Debug, Default)]
pub struct Args {
    pub targets: Vec<OpenTarget>,
    /// `-multiInst`: çalışan pencereye gönderme, yenisini aç.
    pub new_window: bool,
}

/// `-n` hem kendinden önceki konumsuz dosyaya hem sonrakilere uygulanır (Notepad++ ile uyumlu).
pub fn parse(args: impl IntoIterator<Item = OsString>, cwd: &Path) -> Args {
    let mut line = None;
    let mut new_window = false;
    let mut out = Vec::new();
    let mut only_files = false;
    for arg in args {
        let text = arg.to_str();
        if !only_files && let Some(s) = text {
            if s == "--" {
                only_files = true;
                continue;
            }
            if let Some(n) = s.strip_prefix("-n").and_then(|n| n.parse::<usize>().ok()) {
                line = Some(n.max(1));
                continue;
            }
            if s.trim_start_matches('-').eq_ignore_ascii_case("multiInst") && s.starts_with('-') {
                new_window = true;
                continue;
            }
            // Bilinmeyen seçenek; aynı adda dosya yoksa atlanır.
            if s.starts_with('-') && !cwd.join(s).exists() {
                continue;
            }
        }
        if arg.is_empty() {
            continue;
        }
        let whole = cwd.join(&arg);
        let target = match text {
            // Diske yalnızca konum ekine benzeyen bir şey varsa bakılır; ölü ağ yolu açılışı bekletmesin.
            Some(s) if split_position(s).1.is_some() && !whole.exists() => {
                let (p, line, column) = split_position(s);
                OpenTarget {
                    path: cwd.join(p),
                    line,
                    column,
                }
            }
            _ => OpenTarget {
                path: whole,
                line: None,
                column: None,
            },
        };
        out.push(target);
    }
    for t in &mut out {
        t.line = t.line.or(line);
        // Başka klasördeki pencereye gönderilebilir.
        t.path = std::path::absolute(&t.path).unwrap_or_else(|_| t.path.clone());
        #[cfg(not(windows))]
        resolve_parents(&mut t.path);
    }
    Args {
        targets: out,
        new_window,
    }
}

/// `..` burada bağlantılar izlenerek çözülür; çözülmezse aynı dosya ikinci kez açılabilir.
#[cfg(not(windows))]
fn resolve_parents(path: &mut PathBuf) {
    if path.components().any(|c| c == std::path::Component::ParentDir)
        && let (Some(dir), Some(name)) = (path.parent(), path.file_name())
        && let Ok(dir) = dir.canonicalize()
    {
        *path = dir.join(name);
    }
}

/// `a.rs:12:3` → (`a.rs`, 12, 3). Sürücü harfindeki `:` konum sayılmaz.
fn split_position(s: &str) -> (&str, Option<usize>, Option<usize>) {
    let tail = |s: &str| -> Option<(usize, usize)> {
        let i = s.rfind(':')?;
        let n = s[i + 1..].parse().ok().filter(|&n| n > 0)?;
        (i > 0).then_some((i, n))
    };
    let Some((i, last)) = tail(s) else {
        return (s, None, None);
    };
    match tail(&s[..i]) {
        Some((j, first)) => (&s[..j], Some(first), Some(last)),
        None => (&s[..i], Some(last), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Vec<(String, Option<usize>, Option<usize>)> {
        parse(args.iter().map(OsString::from), &root())
            .targets
            .into_iter()
            .map(|t| {
                let p = t.path.strip_prefix(root()).unwrap_or(&t.path);
                (p.to_string_lossy().into_owned(), t.line, t.column)
            })
            .collect()
    }

    fn root() -> PathBuf {
        std::path::absolute("olmayan-klasör").unwrap()
    }

    #[test]
    fn new_window_option_and_absolute_paths() {
        let args = |a: &[&str]| parse(a.iter().map(OsString::from), &root());
        assert!(args(&["-multiInst", "a.txt"]).new_window);
        assert!(args(&["-MULTIINST"]).new_window);
        assert!(!args(&["multiInst", "a.txt"]).new_window);
        #[cfg(windows)]
        {
            let t = args(&[r"alt\..\b.txt:4"]).targets;
            assert_eq!((&t[0].path, t[0].line), (&root().join("b.txt"), Some(4)));
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn parent_folders_are_resolved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("alt")).unwrap();
        let t = parse(["alt/../b.txt:4".into()], &root).targets;
        assert_eq!((&t[0].path, t[0].line), (&root.join("b.txt"), Some(4)));
    }

    #[test]
    fn positions() {
        assert_eq!(run(&["yok.txt"]), [("yok.txt".into(), None, None)]);
        assert_eq!(run(&["yok.txt:12"]), [("yok.txt".into(), Some(12), None)]);
        assert_eq!(run(&["yok.txt:12:4"]), [("yok.txt".into(), Some(12), Some(4))]);
        assert_eq!(run(&["yok.txt:"]), [("yok.txt:".into(), None, None)]);
        assert_eq!(run(&["yok.txt:0"]), [("yok.txt:0".into(), None, None)]);
        assert_eq!(run(&["-n7", "yok.txt"]), [("yok.txt".into(), Some(7), None)]);
        assert_eq!(run(&["yok.txt", "-n7"]), [("yok.txt".into(), Some(7), None)]);
        assert_eq!(run(&["-n7", "yok.txt:2"]), [("yok.txt".into(), Some(2), None)]);
        assert_eq!(run(&["--multiInst", ""]), []);
        assert_eq!(run(&["--", "-n5"]), [("-n5".into(), None, None)]);
    }

    #[cfg(windows)]
    #[test]
    fn drive_letter_is_not_a_position() {
        assert_eq!(run(&[r"Q:\yok\a.txt"]), [(r"Q:\yok\a.txt".into(), None, None)]);
        assert_eq!(
            run(&[r"Q:\yok\a.txt:9"]),
            [(r"Q:\yok\a.txt".into(), Some(9), None)]
        );
    }

    #[test]
    fn relative_to_cwd_and_existing_dash_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("-x"), "").unwrap();
        let t = parse([OsString::from("-x"), OsString::from("b.txt:3")], dir.path()).targets;
        assert_eq!(t[0].path, dir.path().join("-x"));
        assert_eq!(t[1].path, dir.path().join("b.txt"));
        assert_eq!(t[1].line, Some(3));
    }
}
