//! Arama hataları; metinler Türkçe ve İngilizcedir.
use std::fmt;
use std::path::PathBuf;

/// Türkçe, İngilizce.
pub(crate) type Text = (&'static str, &'static str);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchError {
    BadPattern(PatternError),
    /// Dosya süzgecindeki hatalı kalıp.
    BadGlob(String),
    /// Aranacak klasör yok veya açılamıyor.
    MissingRoot(PathBuf),
}

impl SearchError {
    /// Kullanıcıya gösterilecek metin. `Display` Türkçedir.
    pub fn message(&self, turkish: bool) -> String {
        match (self, turkish) {
            (Self::BadPattern(e), true) => format!("geçersiz ifade: {}", e.message(true)),
            (Self::BadPattern(e), false) => format!("invalid pattern: {}", e.message(false)),
            (Self::BadGlob(g), true) => format!("geçersiz dosya süzgeci: {g}"),
            (Self::BadGlob(g), false) => format!("invalid file filter: {g}"),
            (Self::MissingRoot(p), true) => format!("klasör bulunamadı veya açılamadı: {}", p.display()),
            (Self::MissingRoot(p), false) => {
                format!("folder not found or cannot be opened: {}", p.display())
            }
        }
    }
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message(true))
    }
}

impl std::error::Error for SearchError {}

/// Arama ifadesindeki hatanın nedeni ve biliniyorsa yeri.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternError {
    /// 1 tabanlı karakter sırası.
    pub column: Option<usize>,
    pub(crate) cause: Text,
}

impl PatternError {
    /// Yalnızca neden ve yer; "geçersiz ifade" öneki içermez.
    pub fn message(&self, turkish: bool) -> String {
        let (tr, en) = self.cause;
        match (self.column, turkish) {
            (Some(c), true) => format!("{tr} ({c}. karakter)"),
            (Some(c), false) => format!("{en} (character {c})"),
            (None, true) => tr.into(),
            (None, false) => en.into(),
        }
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message(true))
    }
}
