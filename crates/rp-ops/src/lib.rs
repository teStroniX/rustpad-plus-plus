//! Seçim/satır dönüşümleri. Saf işlevler: görüntü ve seçimleri alır, `Change` döndürür.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
use rp_text::{Edit, Eol, Selection, Snapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    DuplicateLines,
    DeleteLines,
    MoveLinesUp,
    MoveLinesDown,
    JoinLines,
    SortAscending,
    SortDescending,
    /// "a2" < "a10"
    SortNatural,
    ReverseLines,
    RemoveDuplicateLines,
    RemoveEmptyLines,
    TrimTrailing,
    TrimLeading,
    TabsToSpaces,
    SpacesToTabs,
    Upper,
    Lower,
    TitleCase,
    InvertCase,
    ToggleLineComment,
    JsonFormat,
    JsonMinify,
    ConvertEol(Eol),
}

#[derive(Clone, Debug)]
pub struct OpContext<'a> {
    pub tab_width: usize,
    pub eol: Eol,
    /// Dilin satır yorumu, ör. `//`.
    pub line_comment: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub edits: Vec<Edit>,
    pub selections: Vec<Selection>,
}

#[derive(Debug, thiserror::Error)]
pub enum OpError {
    #[error("geçersiz JSON: {0}")]
    Json(String),
    #[error("bu dil için satır yorumu tanımlı değil")]
    NoComment,
}

/// Seçim boşsa sıralama gibi blok işlemleri tüm belgeye, satır işlemleri imleç satırına uygulanır.
pub fn apply(op: Op, _s: &Snapshot, selections: &[Selection], _ctx: &OpContext) -> Result<Change, OpError> {
    let _ = op;
    Ok(Change {
        edits: vec![],
        selections: selections.to_vec(),
    })
}
