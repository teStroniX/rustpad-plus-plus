//! Kullanıcı ayarları (`settings.toml`) ve makine durumu (`state.toml`).
use crate::fsutil::{move_aside, write_atomic};
use crate::i18n::Lang;
use crate::terminal::{StartIn, Terminal};
use rp_ops::{FormatOptions, KeywordCase, Syntax};
use rp_text::{Eol, FileFormat};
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

/// Kenar panelinde görünen liste.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SidebarView {
    #[default]
    Folder,
    Quick,
    Tabs,
    Search,
    Outline,
    Git,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewEol {
    #[cfg_attr(windows, default)]
    CrLf,
    #[cfg_attr(not(windows), default)]
    Lf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NewEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Windows1254,
}

/// Biçimlendirmede kullanılan girinti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormatIndent {
    #[default]
    Editor,
    TwoSpaces,
    FourSpaces,
    Tab,
}

impl FormatIndent {
    /// Genişlik ve boşluk kullanılıp kullanılmadığı.
    pub fn of(self, s: &Settings) -> (usize, bool) {
        match self {
            Self::Editor => (s.tab_width, s.insert_spaces),
            Self::TwoSpaces => (2, true),
            Self::FourSpaces => (4, true),
            Self::Tab => (s.tab_width, false),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SqlKeywords {
    #[default]
    Keep,
    Upper,
    Lower,
}

/// Kaydederken biçimlendirilen türler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormatTypes {
    pub json: bool,
    pub xml: bool,
    pub html: bool,
    pub css: bool,
    pub sql: bool,
    pub javascript: bool,
}

impl Default for FormatTypes {
    fn default() -> Self {
        Self {
            json: true,
            xml: true,
            html: true,
            css: true,
            sql: true,
            javascript: true,
        }
    }
}

impl FormatTypes {
    pub fn has(&self, s: Syntax) -> bool {
        match s {
            Syntax::Json => self.json,
            Syntax::Xml => self.xml,
            Syntax::Html => self.html,
            Syntax::Css | Syntax::Scss => self.css,
            Syntax::Sql => self.sql,
            Syntax::JavaScript | Syntax::TypeScript => self.javascript,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormatSettings {
    pub on_save: bool,
    pub indent: FormatIndent,
    pub blank_lines: bool,
    pub json_short_arrays: bool,
    pub sql_keywords: SqlKeywords,
    pub sql_columns: bool,
    pub sql_conditions: bool,
    pub css_rule_gap: bool,
    /// TOML'da tablo olduğu için sonda durur.
    pub types: FormatTypes,
}

impl Default for FormatSettings {
    fn default() -> Self {
        let o = FormatOptions::default();
        Self {
            on_save: false,
            indent: FormatIndent::Editor,
            blank_lines: o.blank_lines,
            json_short_arrays: o.json_short_arrays,
            sql_keywords: SqlKeywords::Keep,
            sql_columns: o.sql_columns,
            sql_conditions: o.sql_conditions,
            css_rule_gap: o.css_rule_gap,
            types: FormatTypes::default(),
        }
    }
}

impl FormatSettings {
    pub fn options(&self) -> FormatOptions {
        FormatOptions {
            blank_lines: self.blank_lines,
            json_short_arrays: self.json_short_arrays,
            sql_keywords: match self.sql_keywords {
                SqlKeywords::Keep => KeywordCase::Keep,
                SqlKeywords::Upper => KeywordCase::Upper,
                SqlKeywords::Lower => KeywordCase::Lower,
            },
            sql_columns: self.sql_columns,
            sql_conditions: self.sql_conditions,
            css_rule_gap: self.css_rule_gap,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LanguagePref,
    pub theme: ThemePref,
    /// Boşsa uygulama seçer.
    pub font: String,
    pub font_size: f32,
    pub line_height: f32,
    pub zoom: i32,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub indent_guides: bool,
    /// Satır numaralarının yanında blokları kapatıp açan oklar.
    pub folding: bool,
    /// Son commit'ten beri değişen satırlar kenarda işaretlenir.
    pub git_marks: bool,
    /// İmlecin satırını en son kimin değiştirdiği satırın sonunda yazar.
    pub git_blame: bool,
    /// Kod yazarken öneri listesi kendiliğinden açılır.
    pub completion: bool,
    /// Yeni sürüm günde bir kez denetlenir.
    pub update_check: bool,
    /// Uygulamayla gelen kod parçacıkları önerilir ve Tab ile açılır.
    pub ready_snippets: bool,
    pub line_numbers: bool,
    pub minimap: bool,
    pub toolbar: bool,
    pub sidebar: bool,
    pub sidebar_view: SidebarView,
    pub restore_session: bool,
    pub search_respects_gitignore: bool,
    pub status_bar: bool,
    pub highlight_line: bool,
    pub caret_blink: bool,
    pub caret_width: u8,
    /// Cetvel sütunu; 0 ise çizilmez.
    pub ruler: usize,
    pub auto_indent: bool,
    pub auto_close: bool,
    pub new_eol: NewEol,
    pub new_encoding: NewEncoding,
    pub trim_on_save: bool,
    pub final_newline: bool,
    /// Kaydedilmemiş değişikliği olmayan dosya diskte değişince sorulmadan yenilenir.
    pub auto_reload: bool,
    pub terminal: Terminal,
    pub terminal_command: String,
    pub terminal_inside: bool,
    /// F5 terminal panelinde çalıştırır.
    pub run_inside: bool,
    pub terminal_start: StartIn,
    // Bundan sonrakiler TOML'da tablo olduğu için sonda durur.
    pub format: FormatSettings,
    /// Değiştirilmiş kısayollar.
    pub keys: crate::commands::Overrides,
    /// Uzantıya göre çalıştırma komutları.
    pub run: crate::run::Rules,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePref::System,
            theme: ThemePref::System,
            font: String::new(),
            font_size: 14.0,
            line_height: 1.0,
            zoom: 0,
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            indent_guides: true,
            folding: true,
            git_marks: true,
            git_blame: true,
            completion: true,
            update_check: true,
            ready_snippets: true,
            line_numbers: true,
            minimap: false,
            toolbar: true,
            sidebar: false,
            sidebar_view: SidebarView::Folder,
            restore_session: true,
            search_respects_gitignore: true,
            status_bar: true,
            highlight_line: true,
            caret_blink: true,
            caret_width: 2,
            ruler: 0,
            auto_indent: true,
            auto_close: false,
            new_eol: NewEol::default(),
            new_encoding: NewEncoding::Utf8,
            trim_on_save: false,
            final_newline: false,
            auto_reload: false,
            terminal: Terminal::Auto,
            terminal_command: String::new(),
            terminal_inside: true,
            run_inside: true,
            terminal_start: StartIn::File,
            format: Default::default(),
            keys: Default::default(),
            run: Default::default(),
        }
    }
}

impl Settings {
    /// Yakınlaştırma dahil en küçük ve en büyük yazı.
    const EDITOR_FONT: (f32, f32) = (6.0, 72.0);
    pub const FONT_RANGE: std::ops::RangeInclusive<f32> = 8.0..=40.0;
    pub const TAB_RANGE: std::ops::RangeInclusive<usize> = 1..=16;
    pub const LINE_RANGE: std::ops::RangeInclusive<f32> = 1.0..=2.0;
    pub const CARET_RANGE: std::ops::RangeInclusive<u8> = 1..=4;
    pub const RULER_RANGE: std::ops::RangeInclusive<usize> = 0..=300;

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
        if !self.line_height.is_finite() {
            self.line_height = 1.0;
        }
        self.line_height = self
            .line_height
            .clamp(*Self::LINE_RANGE.start(), *Self::LINE_RANGE.end());
        self.caret_width = self
            .caret_width
            .clamp(*Self::CARET_RANGE.start(), *Self::CARET_RANGE.end());
        self.ruler = self.ruler.min(*Self::RULER_RANGE.end());
    }
    /// Yeni belgelerin biçimi.
    pub fn new_format(&self) -> FileFormat {
        let (encoding, bom) = match self.new_encoding {
            NewEncoding::Utf8 => (encoding_rs::UTF_8, false),
            NewEncoding::Utf8Bom => (encoding_rs::UTF_8, true),
            NewEncoding::Utf16Le => (encoding_rs::UTF_16LE, true),
            NewEncoding::Windows1254 => (encoding_rs::WINDOWS_1254, false),
        };
        let eol = match self.new_eol {
            NewEol::CrLf => Eol::CrLf,
            NewEol::Lf => Eol::Lf,
        };
        FileFormat { encoding, bom, eol }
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
    /// Son güncelleme denetimi (Unix saniyesi) ve o sırada yayında olan sürüm.
    pub update_checked: u64,
    pub update_seen: String,
}

impl MachineState {
    pub fn add_recent(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        self.recent.retain(|r| !same_path(r, &s));
        self.recent.insert(0, s);
        self.recent.truncate(MAX_RECENT);
    }
    /// Başka örneğin eklediği son dosyaları kaybetmemek için diskteki listeyle birleştirir.
    pub fn save_merged(&mut self, path: &Path) -> std::io::Result<()> {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(disk) = toml::from_str::<Self>(&text)
        {
            for r in disk.recent {
                if self.recent.len() < MAX_RECENT && !self.recent.iter().any(|x| same_path(x, &r)) {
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

/// Windows büyük/küçük harfi ayırmaz.
pub fn same_path(a: &str, b: &str) -> bool {
    a == b || (cfg!(windows) && a.eq_ignore_ascii_case(b))
}

/// `RUSTPAD_DATA_DIR`, yoksa sistemin ayar klasörü: `%APPDATA%\Rustpad++`,
/// `~/Library/Application Support/Rustpad++` veya `~/.config/rustpad-plus-plus`.
pub fn data_dir(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    let get = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    get("RUSTPAD_DATA_DIR")
        .or_else(|| {
            if cfg!(windows) {
                return get("APPDATA").map(|p| p.join("Rustpad++"));
            }
            let home = get("HOME").filter(|p| p.is_absolute());
            if cfg!(target_os = "macos") {
                return home.map(|p| p.join("Library/Application Support/Rustpad++"));
            }
            let config = get("XDG_CONFIG_HOME").filter(|p| p.is_absolute());
            config
                .or_else(|| home.map(|p| p.join(".config")))
                .map(|p| p.join("rustpad-plus-plus"))
        })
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
            format: FormatSettings {
                sql_keywords: SqlKeywords::Upper,
                types: FormatTypes {
                    sql: false,
                    ..Default::default()
                },
                ..Default::default()
            },
            keys: [
                ("Save".to_owned(), vec!["Ctrl+S".to_owned()]),
                ("Undo".to_owned(), vec![]),
            ]
            .into(),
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
            line_height: 9.0,
            caret_width: 0,
            ruler: 9000,
            ..Default::default()
        };
        s.sanitize();
        assert_eq!((s.font_size, s.tab_width, s.zoom), (14.0, 1, 58));
        assert_eq!((s.line_height, s.caret_width, s.ruler), (2.0, 1, 300));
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
        let want: &[&str] = if cfg!(windows) {
            &["B.txt", "a.txt"]
        } else {
            &["B.txt", "b.txt", "a.txt"]
        };
        assert_eq!(load::<MachineState>(&p).value.recent, want);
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
        let only = |name: &'static str, v: &'static str| data_dir(move |k| (k == name).then(|| v.into()));
        if cfg!(windows) {
            assert_eq!(only("APPDATA", "Y"), Path::new("Y").join("Rustpad++"));
        } else if cfg!(target_os = "macos") {
            let want = "/Users/x/Library/Application Support/Rustpad++";
            assert_eq!(only("HOME", "/Users/x"), Path::new(want));
        } else {
            assert_eq!(
                only("HOME", "/home/x"),
                Path::new("/home/x/.config/rustpad-plus-plus")
            );
            assert_eq!(only("XDG_CONFIG_HOME", "/c"), Path::new("/c/rustpad-plus-plus"));
        }
    }
}
