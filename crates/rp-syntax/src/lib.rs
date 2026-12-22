//! Dil algılama ve artımlı renklendirme. ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
mod highlighter;
mod kind;
mod lang;
mod parse;

pub use highlighter::Highlighter;

use std::ops::Range;
use std::path::Path;

/// Temadan bağımsız sözcük türü; renge `rp-editor` teması çevirir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Text,
    Comment,
    String,
    Escape,
    Number,
    Constant,
    Keyword,
    Operator,
    Punctuation,
    Function,
    Type,
    Variable,
    Property,
    Tag,
    Attribute,
    Macro,
    Heading,
    Link,
    Inserted,
    Deleted,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub name: &'static str,
    pub line_comment: Option<&'static str>,
}

pub const PLAIN_TEXT: Language = Language {
    name: "Plain Text",
    line_comment: None,
};

/// Alfabetik dil listesi (ilk öğe `PLAIN_TEXT`).
pub fn languages() -> &'static [Language] {
    lang::languages()
}

/// Dil tanımlarını önceden yükler. Açılışta arka plan iş parçacığından çağrılabilir; zorunlu değildir.
pub fn preload() {
    lang::languages();
}

/// Dosya adı, uzantı ve ilk satıra göre dil.
pub fn detect(path: Option<&Path>, first_line: &str) -> Language {
    lang::detect(path, first_line)
}

/// Satır içi, satır başına göreli bayt aralığı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: TokenKind,
}
