//! Seçim/satır dönüşümleri. Saf işlevler: görüntü ve seçimleri alır, `Change` döndürür.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
//!
//! **Kapsam.** Sıralama, ters çevirme, yinelenen/boş satır silme, kırpma ve sekme dönüşümü:
//! boş olmayan seçimlerin satırları; hiç seçim yoksa tüm belge. Çoğalt/sil/taşı/birleştir/yorum:
//! imleç veya seçim satırları. Harf dönüşümü: yalnızca seçili metin. JSON: seçili metin, yoksa
//! tüm belge. `ConvertEol`: her zaman tüm belge.
//!
//! **Son satır.** Belge `\n` ile bitiyorsa sondaki boş satır gerçek satır sayılmaz: sıralanmaz,
//! taşınmaz, silinmez. Belgenin satır sonuyla bitip bitmediği hiçbir işlemde değişmez
//! (tüm satırların silinmesi ve satır sonsuz belgede boş satırın sona gelmesi dışında).
//!
//! **Sıralama.** Türk alfabesine göredir ve önce harf büyüklüğünü yok sayar; eşitlikte bayt sırası
//! belirler. Diğer karakterler kod noktası sırasındadır. Yinelenen satır silme bayt bayt karşılaştırır.
//!
//! **Türkçe i.** Harf dönüşümü dilden bağımsız Unicode kuralıdır: `i`→`I`, `I`→`i`, `ı`→`I`.
//! Tek fark, `İ` küçültülünce birleşik noktalı `i̇` yerine düz `i` olur.
mod case;
mod collate;
mod json;
mod lines;
mod map;
mod text;

#[cfg(test)]
mod tests;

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
    /// Yalnızca boşluk içeren satırları da siler.
    RemoveEmptyLines,
    TrimTrailing,
    TrimLeading,
    /// Satırdaki tüm sekmeler, sütun hizası korunarak.
    TabsToSpaces,
    /// Yalnızca satır başı girintisi.
    SpacesToTabs,
    Upper,
    Lower,
    TitleCase,
    InvertCase,
    ToggleLineComment,
    JsonFormat,
    JsonMinify,
    /// CR-only belgeler bellekte LF tutulduğu için `Cr`, `Lf` ile aynı düzenlemeyi üretir.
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
/// Yapılacak bir şey yoksa `edits` boştur ve seçimler aynen döner.
pub fn apply(op: Op, s: &Snapshot, selections: &[Selection], ctx: &OpContext) -> Result<Change, OpError> {
    let unchanged = || Change {
        edits: vec![],
        selections: selections.to_vec(),
    };
    // Satır indeksi eksikken satır sınırları bilinmez; buffer da düzenleme kabul etmez.
    if !s.index_ready() {
        return Ok(unchanged());
    }
    let sels: Vec<Selection> = selections
        .iter()
        .map(|x| Selection {
            anchor: x.anchor.min(s.len()),
            head: x.head.min(s.len()),
        })
        .collect();
    let (edits, sels) = match op {
        Op::DuplicateLines => lines::duplicate(s, &sels, ctx),
        Op::DeleteLines => lines::delete(s, &sels),
        Op::MoveLinesUp => lines::move_up(s, &sels),
        Op::MoveLinesDown => lines::move_down(s, &sels),
        Op::JoinLines => lines::join(s, &sels),
        Op::SortAscending => lines::reorder(s, &sels, lines::Order::Ascending),
        Op::SortDescending => lines::reorder(s, &sels, lines::Order::Descending),
        Op::SortNatural => lines::reorder(s, &sels, lines::Order::Natural),
        Op::ReverseLines => lines::reorder(s, &sels, lines::Order::Reverse),
        Op::RemoveDuplicateLines => lines::remove_duplicates(s, &sels),
        Op::RemoveEmptyLines => lines::remove_empty(s, &sels),
        Op::TrimTrailing => text::trim(s, &sels, false),
        Op::TrimLeading => text::trim(s, &sels, true),
        Op::TabsToSpaces => text::tabs_to_spaces(s, &sels, ctx.tab_width.max(1)),
        Op::SpacesToTabs => text::spaces_to_tabs(s, &sels, ctx.tab_width.max(1)),
        Op::Upper | Op::Lower | Op::TitleCase | Op::InvertCase => case::convert(s, &sels, op),
        Op::ToggleLineComment => {
            let marker = ctx
                .line_comment
                .filter(|m| !m.is_empty())
                .ok_or(OpError::NoComment)?;
            text::toggle_comment(s, &sels, marker.as_bytes())
        }
        Op::JsonFormat => json::convert(s, &sels, Some(ctx)).map_err(OpError::Json)?,
        Op::JsonMinify => json::convert(s, &sels, None).map_err(OpError::Json)?,
        Op::ConvertEol(eol) => text::convert_eol(s, &sels, eol),
    };
    if edits.is_empty() {
        return Ok(unchanged());
    }
    Ok(Change {
        edits: map::coalesce(s, edits, map::MAX_EDITS),
        selections: map::dedup(sels),
    })
}
