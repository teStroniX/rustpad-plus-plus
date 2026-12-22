//! Kullanıcı ayarları (`settings.toml`) ve makine durumu (`state.toml`).
use crate::fsutil::{move_aside, write_atomic};
use crate::i18n::Lang;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub const MAX_RECENT: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePref {
    #[default]
    System,
    Turkish,
    English,
}

impl LanguagePref {
    pub fn resolve(self) -> Lang {
        match self {
            Self::System => Lang::system(),
            Self::Turkish => Lang::Tr,
            Self::English => Lang::En,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
    Dracula,
    OneDark,
    Monokai,
    Nord,
    TokyoNight,
    CatppuccinMocha,
    GruvboxDark,
    SolarizedDark,
    GithubDark,
    GithubLight,
    OneLight,
    CatppuccinLatte,
    GruvboxLight,
    SolarizedLight,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LanguagePref,
    pub theme: ThemePref,
    pub font_size: f32,
    pub zoom: i32,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub line_numbers: bool,
    pub minimap: bool,
    pub toolbar: bool,
    pub sidebar: bool,
    pub restore_session: bool,
    pub search_respects_gitignore: bool,
    /// Uzantıya göre çalıştırma komutları. TOML'da tablo olduğu için sonda durur.
    pub run: crate::run::Rules,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePref::System,
            theme: ThemePref::System,
            font_size: 14.0,
            zoom: 0,
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            line_numbers: true,
            minimap: false,
            toolbar: true,
            sidebar: false,
            restore_session: true,
            search_respects_gitignore: true,
            run: Default::default(),
        }
    }
}

impl Settings {
    /// Yakınlaştırma dahil en küçük ve en büyük yazı.
    const EDITOR_FONT: (f32, f32) = (6.0, 72.0);
    pub const FONT_RANGE: std::ops::RangeInclusive<f32> = 8.0..=40.0;
    pub const TAB_RANGE: std::ops::RangeInclusive<usize> = 1..=16;

    /// Elle yazılmış uç değerleri güvenli aralığa çeker.
    pub fn sanitize(&mut self) {
        if !self.font_size.is_finite() {
            self.font_size = 14.0;
        }
        self.font_size = self
            .font_size
            .clamp(*Self::FONT_RANGE.start(), *Self::FONT_RANGE.end());
        // Sınır yazı boyutuna göredir; boyutu değiştirmeyen "ölü" adımlar birikmez.
        let (min, max) = Self::EDITOR_FONT;
        self.zoom = self.zoom.clamp(
            (min - self.font_size).ceil() as i32,
            (max - self.font_size).floor() as i32,
        );
        self.tab_width = self
            .tab_width
            .clamp(*Self::TAB_RANGE.start(), *Self::TAB_RANGE.end());
    }
    pub fn editor_font_size(&self) -> f32 {
        (self.font_size + self.zoom as f32).clamp(Self::EDITOR_FONT.0, Self::EDITOR_FONT.1)
    }
    pub fn zoom_percent(&self) -> u32 {
        (self.editor_font_size() / self.font_size * 100.0).round() as u32
    }
}

/// Oturumlar arası ortak, ayar sayılmayan bilgiler.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineState {
    pub recent: Vec<String>,
    pub window: Option<[f32; 2]>,
    pub maximized: bool,
}

impl MachineState {
    pub fn add_recent(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        self.recent.retain(|r| !r.eq_ignore_ascii_case(&s));
        self.recent.insert(0, s);
        self.recent.truncate(MAX_RECENT);
    }
    /// Başka örneğin eklediği son dosyaları kaybetmemek için diskteki listeyle birleştirir.
    pub fn save_merged(&mut self, path: &Path) -> std::io::Result<()> {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(disk) = toml::from_str::<Self>(&text)
        {
            for r in disk.recent {
                if self.recent.len() < MAX_RECENT && !self.recent.iter().any(|x| x.eq_ignore_ascii_case(&r)) {
                    self.recent.push(r);
                }
            }
        }
        save(path, self)
    }
}

pub struct Loaded<T> {
    pub value: T,
    /// Dosya okunamadıysa üzerine yazılmaz.
    pub writable: bool,
    pub problem: Option<Problem>,
}

#[derive(Debug)]
pub enum Problem {
    Corrupt(PathBuf),
    Unreadable(String),
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Loaded<T> {
    let fallback = |writable, problem| Loaded {
        value: T::default(),
        writable,
        problem,
    };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return fallback(true, None),
        Err(e) => return fallback(false, Some(Problem::Unreadable(e.to_string()))),
    };
    let parsed = String::from_utf8(bytes)
        .ok()
        .and_then(|t| toml::from_str(t.trim_start_matches('\u{feff}')).ok());
    match parsed {
        Some(value) => Loaded {
            value,
            writable: true,
            problem: None,
        },
        None => match move_aside(path) {
            Ok(to) => fallback(true, Some(Problem::Corrupt(to))),
            Err(e) => fallback(false, Some(Problem::Unreadable(e.to_string()))),
        },
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = toml::to_string_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, |w| w.write_all(text.as_bytes()))
}

/// `RUSTPAD_DATA_DIR`, yoksa `%APPDATA%\Rustpad++`.
pub fn data_dir(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    let get = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    get("RUSTPAD_DATA_DIR")
        .or_else(|| get("APPDATA").map(|p| p.join("Rustpad++")))
        .unwrap_or_else(|| std::env::temp_dir().join("Rustpad++"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            zoom: 3,
            theme: ThemePref::TokyoNight,
            language: LanguagePref::Turkish,
            run: [("py".to_owned(), "py -3 \"{file}\"".to_owned())].into(),
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load::<Settings>(&p).value, s);
        std::fs::write(&p, "word_wrap = true\nunknown = 1\n").unwrap();
        let l = load::<Settings>(&p);
        assert!(l.problem.is_none() && l.value.word_wrap && l.value.line_numbers);
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        for bad in [b"zoom = [[[".as_slice(), b"\xff\xfe\x00", b"zoom = \"x\""] {
            std::fs::write(&p, bad).unwrap();
            let l = load::<Settings>(&p);
            assert_eq!(l.value, Settings::default());
            let Some(Problem::Corrupt(to)) = l.problem else {
                panic!("taşınmalıydı")
            };
            assert_eq!(std::fs::read(to).unwrap(), bad);
            assert!(!p.exists());
        }
    }

    #[test]
    fn unreadable_file_is_not_overwritable() {
        let dir = tempfile::tempdir().unwrap();
        // Klasörü dosya gibi okumak G/Ç hatası verir.
        assert!(!load::<Settings>(dir.path()).writable);
    }

    #[test]
    fn zoom_steps_are_never_dead() {
        for font_size in [8.0, 14.0, 40.0] {
            let mut s = Settings {
                font_size,
                ..Default::default()
            };
            for delta in [-1, 1] {
                for _ in 0..200 {
                    s.zoom += delta;
                    s.sanitize();
                }
                let end = s.editor_font_size();
                s.zoom -= delta;
                s.sanitize();
                assert_eq!((end - s.editor_font_size()).abs(), 1.0);
            }
        }
    }

    #[test]
    fn sanitize_limits() {
        let mut s = Settings {
            font_size: f32::NAN,
            tab_width: 0,
            zoom: 900,
            ..Default::default()
        };
        s.sanitize();
        assert_eq!((s.font_size, s.tab_width, s.zoom), (14.0, 1, 58));
    }

    #[test]
    fn recent_merges_with_other_instance() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.toml");
        let (mut a, mut b) = (MachineState::default(), MachineState::default());
        a.add_recent(Path::new("a.txt"));
        a.save_merged(&p).unwrap();
        b.add_recent(Path::new("b.txt"));
        b.add_recent(Path::new("B.txt"));
        b.save_merged(&p).unwrap();
        assert_eq!(load::<MachineState>(&p).value.recent, ["B.txt", "a.txt"]);
    }

    #[test]
    fn data_dir_override() {
        let var = |k: &str| {
            Some(match k {
                "RUSTPAD_DATA_DIR" => "X".into(),
                _ => "Y".into(),
            })
        };
        assert_eq!(data_dir(var), PathBuf::from("X"));
        let only_appdata = |k: &str| (k == "APPDATA").then(|| "Y".into());
        assert_eq!(data_dir(only_appdata), Path::new("Y").join("Rustpad++"));
    }
}
