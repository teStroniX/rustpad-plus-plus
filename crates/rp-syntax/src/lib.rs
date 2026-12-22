//! Dil algılama ve artımlı renklendirme. ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
use rp_text::{Edit, Snapshot};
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
    &[PLAIN_TEXT]
}

/// Dosya adı, uzantı ve ilk satıra göre dil.
pub fn detect(_path: Option<&Path>, _first_line: &str) -> Language {
    PLAIN_TEXT
}

/// Satır içi, satır başına göreli bayt aralığı.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

pub struct Highlighter {
    language: Language,
}

impl Highlighter {
    pub fn new(language: Language) -> Self {
        Self { language }
    }
    pub fn language(&self) -> Language {
        self.language
    }
    /// `edits` uygulandıktan sonra, yeni görüntüyle çağrılır. `edits` önceki koordinatlardadır.
    pub fn edited(&mut self, _before: &Snapshot, _edits: &[Edit], _after: &Snapshot) {}
    /// Satırları renklendirir. Çağrı başına yaklaşık `budget` süresini aşmaz; yetişmeyen satırlar
    /// boş döner ve ikinci değer `true` olur (arayüz yeniden çizim ister).
    pub fn highlight(
        &mut self,
        _s: &Snapshot,
        lines: Range<usize>,
        _budget: std::time::Duration,
    ) -> (Vec<Vec<Span>>, bool) {
        (vec![vec![]; lines.len()], false)
    }
}
