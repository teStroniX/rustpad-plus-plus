//! Seçim/satır dönüşümleri. Saf işlevler: görüntü ve seçimleri alır, `Change` döndürür.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
//!
//! **Kapsam.** Sıralama, ters çevirme, yinelenen/boş satır silme, kırpma ve sekme dönüşümü:
//! boş olmayan seçimlerin satırları; hiç seçim yoksa tüm belge. Çoğalt/sil/taşı/birleştir/yorum:
//! imleç veya seçim satırları. Harf dönüşümü: yalnızca seçili metin. Kodlama
//! dönüşümleri: seçili metin, yoksa hata; `NewGuid` seçimlerin yerine, imleçlere yazar. Biçimlendirme ve küçültme: seçili metin, yoksa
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
mod encode;
mod format;
mod lines;
mod map;
mod merge;
mod text;

#[cfg(test)]
mod tests;

pub use encode::{base64_decode, base64_encode, new_guid, utc_date};
pub use format::{FormatOptions, KeywordCase, Syntax, SyntaxError};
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
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
    /// Unix zamanını UTC tarihe çevirir.
    TimeToDate,
    DateToTime,
    /// Metnin UTF-8 baytlarının özeti.
    Sha256,
    /// Her imlece ayrı bir rastgele GUID yazar.
    NewGuid,
    ToggleLineComment,
    /// Belge türüne göre biçimlendirir.
    Format,
    /// Gereksiz boşlukları ve yorumları siler.
    Minify,
    /// CR-only belgeler bellekte LF tutulduğu için `Cr`, `Lf` ile aynı düzenlemeyi üretir.
    ConvertEol(Eol),
    /// Seçili satırları bir düzey girintiler; birden çok satırda boş olanlar atlanır.
    Indent,
    /// Satır başından en çok bir düzey girinti siler.
    Outdent,
    /// Boş olmayan belgenin son satırını sonlandırır.
    FinalNewline,
}

#[derive(Clone, Debug)]
pub struct OpContext<'a> {
    pub tab_width: usize,
    pub eol: Eol,
    /// Dilin satır yorumu, ör. `//`.
    pub line_comment: Option<&'a str>,
    /// `Indent` sekme yerine `tab_width` boşluk ekler.
    pub insert_spaces: bool,
    /// Belgenin türü; `None` ise içerikten anlaşılmaya çalışılır.
    pub syntax: Option<Syntax>,
    pub format: FormatOptions,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub edits: Vec<Edit>,
    pub selections: Vec<Selection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    Syntax(SyntaxError),
    NoComment,
    /// Bu tür için biçimlendirici yok.
    NoFormat,
    /// Dönüştürülecek metin seçilmemiş.
    NoSelection,
    NotBase64,
    /// Çözülen veri metin değil.
    NotText,
    NotTime,
    NotDate,
    /// İşletim sistemi rastgele sayı vermedi.
    NoRandom,
}

impl OpError {
    /// Kullanıcıya gösterilecek metin, Türkçe veya İngilizce. `Display` Türkçedir.
    pub fn message(&self, turkish: bool) -> String {
        match self {
            Self::Syntax(e) => e.message(turkish),
            Self::NoFormat if turkish => "bu belge türü için biçimlendirme desteklenmiyor".into(),
            Self::NoFormat => "formatting is not supported for this document type".into(),
            Self::NoSelection if turkish => "önce dönüştürülecek metni seçin".into(),
            Self::NoSelection => "select the text to convert first".into(),
            Self::NotBase64 if turkish => "seçili metin geçerli Base64 değil".into(),
            Self::NotBase64 => "the selected text is not valid Base64".into(),
            Self::NotText if turkish => "çözülen veri UTF-8 metin değil; metin değiştirilmedi".into(),
            Self::NotText => "the decoded data is not UTF-8 text; nothing was changed".into(),
            Self::NotTime if turkish => "seçili metin Unix zamanı değil (örnek: 1766587919)".into(),
            Self::NotTime => "the selected text is not a Unix time (example: 1766587919)".into(),
            Self::NotDate if turkish => "seçili metin tarih değil (örnek: 2026-12-24 14:51:59)".into(),
            Self::NotDate => "the selected text is not a date (example: 2026-12-24 14:51:59)".into(),
            Self::NoRandom if turkish => "sistemden rastgele sayı alınamadı".into(),
            Self::NoRandom => "the system did not provide random numbers".into(),
            Self::NoComment if turkish => "bu dil için satır yorumu tanımlı değil".into(),
            Self::NoComment => "no line comment is defined for this language".into(),
        }
    }
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message(true))
    }
}

impl std::error::Error for OpError {}

/// Seçim ne olursa olsun tüm belgeye uygular; seçimler yalnızca yeni yerlerine taşınır.
pub fn apply_whole(
    op: Op,
    s: &Snapshot,
    selections: &[Selection],
    ctx: &OpContext,
) -> Result<Change, OpError> {
    let edits = apply(op, s, &[], ctx)?.edits;
    let selections = map::Mapper::new(&edits).selections(selections, false);
    Ok(Change { edits, selections })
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
    let merged = |(edits, sels): lines::Outcome| (map::coalesce(s, edits), sels);
    let (edits, sels) = match op {
        Op::DuplicateLines => merged(lines::duplicate(s, &sels, ctx)),
        Op::DeleteLines => merged(lines::delete(s, &sels)),
        Op::MoveLinesUp => merged(lines::move_up(s, &sels)),
        Op::MoveLinesDown => merged(lines::move_down(s, &sels)),
        Op::JoinLines => merged(lines::join(s, &sels)),
        Op::SortAscending => merged(lines::reorder(s, &sels, lines::Order::Ascending)),
        Op::SortDescending => merged(lines::reorder(s, &sels, lines::Order::Descending)),
        Op::SortNatural => merged(lines::reorder(s, &sels, lines::Order::Natural)),
        Op::ReverseLines => merged(lines::reorder(s, &sels, lines::Order::Reverse)),
        Op::RemoveDuplicateLines => merged(lines::remove_duplicates(s, &sels)),
        Op::RemoveEmptyLines => merged(lines::remove_empty(s, &sels)),
        Op::TrimTrailing => text::trim(s, &sels, false),
        Op::TrimLeading => text::trim(s, &sels, true),
        Op::TabsToSpaces => text::tabs_to_spaces(s, &sels, ctx.tab_width.max(1)),
        Op::SpacesToTabs => text::spaces_to_tabs(s, &sels, ctx.tab_width.max(1)),
        Op::Upper | Op::Lower | Op::TitleCase | Op::InvertCase => case::convert(s, &sels, op),
        Op::Base64Encode
        | Op::Base64Decode
        | Op::UrlEncode
        | Op::UrlDecode
        | Op::TimeToDate
        | Op::DateToTime
        | Op::Sha256
        | Op::NewGuid => encode::convert(s, &sels, op)?,
        Op::ToggleLineComment => {
            let marker = ctx
                .line_comment
                .filter(|m| !m.is_empty())
                .ok_or(OpError::NoComment)?;
            text::toggle_comment(s, &sels, marker.as_bytes())
        }
        Op::FinalNewline => {
            let ends = s.is_empty() || s.byte_at(s.len() - 1) == Some(b'\n');
            let edit = Edit {
                range: s.len()..s.len(),
                insert: lines::eol_bytes(ctx.eol).to_vec(),
            };
            (if ends { vec![] } else { vec![edit] }, sels)
        }
        Op::Format => format::convert(s, &sels, true, ctx)?,
        Op::Minify => format::convert(s, &sels, false, ctx)?,
        Op::ConvertEol(eol) => text::convert_eol(s, &sels, eol),
        Op::Indent => text::indent(s, &sels, ctx.tab_width.max(1), ctx.insert_spaces),
        Op::Outdent => text::outdent(s, &sels, ctx.tab_width.max(1)),
    };
    if edits.is_empty() {
        return Ok(unchanged());
    }
    Ok(Change {
        edits,
        selections: map::dedup(sels),
    })
}
