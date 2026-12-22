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

/// `-n` hem kendinden önceki konumsuz dosyaya hem sonrakilere uygulanır (Notepad++ ile uyumlu).
pub fn parse(args: impl IntoIterator<Item = OsString>, cwd: &Path) -> Vec<OpenTarget> {
    let mut line = None;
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
            Some(s) if !whole.exists() => {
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
    }
    out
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
        parse(args.iter().map(OsString::from), Path::new(""))
            .into_iter()
            .map(|t| (t.path.to_string_lossy().into_owned(), t.line, t.column))
            .collect()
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
        let t = parse([OsString::from("-x"), OsString::from("b.txt:3")], dir.path());
        assert_eq!(t[0].path, dir.path().join("-x"));
        assert_eq!(t[1].path, dir.path().join("b.txt"));
        assert_eq!(t[1].line, Some(3));
    }
}
