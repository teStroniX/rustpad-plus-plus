//! Belgeyi türüne göre biçimlendirme ve küçültme.
//!
//! Hiçbir dil ayrıştırılıp yeniden yazılmaz; sözcükler aynen kalır, yalnızca aralarındaki boşluk
//! (küçültmede yorumlar da) değişir. Sonuç yeniden sözcüklere ayrılıp özgünüyle karşılaştırılır;
//! uyuşmazsa belgeye dokunulmaz.
mod css;
pub(crate) mod json;
mod markup;
mod script;
mod sql;

#[cfg(test)]
mod tests;

use crate::case::selected;
use crate::lines::{Outcome, eol_bytes};
use crate::map::Mapper;
use crate::{OpContext, OpError};
use rp_text::{Edit, Selection, Snapshot};
use std::ops::Range;

/// Biçimlendirilebilen türler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Json,
    Xml,
    Html,
    Css,
    /// `//` yorumu olan CSS türevleri: SCSS ve Less.
    Scss,
    Sql,
    JavaScript,
    TypeScript,
}

impl Syntax {
    /// `rp-syntax` dil adına karşılık gelen tür.
    pub fn of_language(name: &str) -> Option<Self> {
        Some(match name {
            "JSON" => Self::Json,
            "XML" | "SVG" => Self::Xml,
            "HTML" => Self::Html,
            "CSS" => Self::Css,
            "SCSS" | "Less" => Self::Scss,
            "SQL" => Self::Sql,
            // JSX içeriği görülürse işlem hata verir.
            "JavaScript" | "TypeScript JSX" => Self::JavaScript,
            "TypeScript" => Self::TypeScript,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Xml => "XML",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Scss => "SCSS/Less",
            Self::Sql => "SQL",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
        }
    }
}

/// SQL'in ayrılmış sözcüklerinin yazımı.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeywordCase {
    #[default]
    Keep,
    Upper,
    Lower,
}

/// Biçimlendirme tercihleri; küçültmeyi etkilemez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOptions {
    /// Bölümler arasındaki boş satırların biri kalır; değilse hepsi silinir.
    pub blank_lines: bool,
    /// Satıra sığan, yalnızca basit değerler içeren diziler tek satırda durur.
    pub json_short_arrays: bool,
    pub sql_keywords: KeywordCase,
    /// Virgülle ayrılan sütunların her biri kendi satırına gelir.
    pub sql_columns: bool,
    /// Koşuldaki `AND` ve `OR` satır başına gelir.
    pub sql_conditions: bool,
    /// Üst düzey kurallar boş satırla ayrılır.
    pub css_rule_gap: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            blank_lines: true,
            json_short_arrays: false,
            sql_keywords: KeywordCase::Keep,
            sql_columns: true,
            sql_conditions: true,
            css_rule_gap: true,
        }
    }
}

/// Hata nedeni: Türkçe, İngilizce.
pub(crate) type Cause = (&'static str, &'static str);
/// Girdideki konumuyla.
type Error = (usize, Cause);

/// İçeriğin çözümlenemediği yer ve nedeni.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub syntax: Syntax,
    /// 1 tabanlı.
    pub line: usize,
    /// 1 tabanlı, karakter sayısı.
    pub column: usize,
    cause: Cause,
}

impl SyntaxError {
    pub fn message(&self, turkish: bool) -> String {
        let (name, line, column, (tr, en)) = (self.syntax.name(), self.line, self.column, self.cause);
        if turkish {
            format!("geçersiz {name}: satır {line}, sütun {column}: {tr}")
        } else {
            format!("invalid {name}: line {line}, column {column}: {en}")
        }
    }
}

pub(crate) struct Style {
    /// Bir düzey girinti.
    pub unit: Vec<u8>,
    pub eol: &'static [u8],
    /// Seçimin ilk satırının girintisi; bütün yeni satırların başına gelir.
    pub base: Vec<u8>,
    pub options: FormatOptions,
}

impl Style {
    fn newline(&self, out: &mut Vec<u8>, depth: usize) {
        out.extend_from_slice(self.eol);
        out.extend_from_slice(&self.base);
        for _ in 0..depth {
            out.extend_from_slice(&self.unit);
        }
    }
    /// `blank`: araya bir boş satır koyar. Çıktının en başında bir şey yapmaz.
    fn line(&self, out: &mut Vec<u8>, blank: bool, depth: usize) {
        if !out.is_empty() {
            if blank {
                out.extend_from_slice(self.eol);
            }
            self.newline(out, depth);
        }
    }
}

const UNSAFE: Cause = (
    "biçimlendirme içeriği değiştirecekti, belgeye dokunulmadı",
    "formatting would have changed the content, nothing was modified",
);

/// Bundan çok boşluk değişikliği tek düzenlemede birleştirilir.
const MAX_GAPS: usize = 20_000;

/// Seçili metni, yoksa tüm belgeyi dönüştürür. Baştaki ve sondaki boşluklara dokunulmaz.
pub(crate) fn convert(
    s: &Snapshot,
    sels: &[Selection],
    pretty: bool,
    ctx: &OpContext,
) -> Result<Outcome, OpError> {
    let mut scopes = selected(sels);
    let whole = scopes.is_empty();
    if whole {
        scopes.push(0..s.len());
    }
    let mut edits = vec![];
    for scope in scopes {
        let data = s.read(scope.clone());
        let from = data.iter().position(|&b| !is_ws(b)).unwrap_or(data.len());
        let to = data.iter().rposition(|&b| !is_ws(b)).map_or(from, |i| i + 1);
        let start = scope.start + from;
        let style = pretty.then(|| {
            let line = s.line_start(s.line_of(start)).unwrap_or(0);
            let lead = if whole { vec![] } else { s.read(line..start) };
            Style {
                unit: if ctx.insert_spaces {
                    vec![b' '; ctx.tab_width.max(1)]
                } else {
                    b"\t".to_vec()
                },
                eol: eol_bytes(ctx.eol),
                base: if lead.iter().all(|b| is_blank(*b)) {
                    lead
                } else {
                    vec![]
                },
                options: ctx.format,
            }
        });
        let old = &data[from..to];
        let (syntax, new) = reformat_any(old, ctx.syntax, style.as_ref())?;
        let new = new.map_err(|(at, cause)| {
            let pos = start + at;
            let line = s.line_of(pos);
            let before = s.read(s.line_start(line).unwrap_or(0)..pos);
            OpError::Syntax(SyntaxError {
                syntax,
                line: line + 1,
                column: String::from_utf8_lossy(&before).chars().count() + 1,
                cause,
            })
        })?;
        if new != old {
            match gaps(old, &new) {
                Some(list) => edits.extend(list.into_iter().map(|(r, insert)| Edit {
                    range: start + r.start..start + r.end,
                    insert,
                })),
                None => edits.push(Edit {
                    range: start..start + old.len(),
                    insert: new,
                }),
            }
        }
    }
    let sels = Mapper::new(&edits).selections(sels, false);
    Ok((edits, sels))
}

type Formatted = Result<Vec<u8>, Error>;

/// Dilin biçimlendiricisi yoksa içeriğe bakar; SQL içindeki seçili JSON da tanınır.
fn reformat_any(
    b: &[u8],
    syntax: Option<Syntax>,
    style: Option<&Style>,
) -> Result<(Syntax, Formatted), OpError> {
    let looks_json = matches!(b.first(), Some(b'{' | b'['));
    let syntax = match syntax {
        Some(Syntax::Sql) if looks_json => match json::reformat(b, style) {
            Ok(v) => return Ok((Syntax::Json, Ok(v))),
            Err(_) => Syntax::Sql,
        },
        Some(s) => s,
        None if looks_json => Syntax::Json,
        None if starts_with_ci(b, b"<!doctype html") || starts_with_ci(b, b"<html") => Syntax::Html,
        None if b.first() == Some(&b'<') => Syntax::Xml,
        None => return Err(OpError::NoFormat),
    };
    Ok((syntax, reformat(b, syntax, style)))
}

pub(crate) fn reformat(b: &[u8], syntax: Syntax, style: Option<&Style>) -> Formatted {
    match syntax {
        Syntax::Json => json::reformat(b, style),
        Syntax::Xml => markup::reformat(b, false, style),
        Syntax::Html => markup::reformat(b, true, style),
        Syntax::Css => css::reformat(b, false, style),
        Syntax::Scss => css::reformat(b, true, style),
        Syntax::Sql => sql::reformat(b, style),
        Syntax::JavaScript => script::reformat(b, true, style),
        Syntax::TypeScript => script::reformat(b, false, style),
    }
}

/// Yalnızca boşluklar ve harflerin büyüklüğü değiştiyse değişen aralıklar; imleç ve yer imleri
/// yerinde kalır.
fn gaps(old: &[u8], new: &[u8]) -> Option<Vec<(Range<usize>, Vec<u8>)>> {
    let run = |b: &[u8], i: usize| i + b[i..].iter().take_while(|c| is_ws(**c)).count();
    let (mut i, mut j) = (0, 0);
    let mut list: Vec<(Range<usize>, Vec<u8>)> = vec![];
    loop {
        let (a, b) = (run(old, i), run(new, j));
        if old[i..a] != new[j..b] {
            if list.len() == MAX_GAPS {
                return None;
            }
            match list.last_mut() {
                Some((r, text)) if r.end == i => {
                    r.end = a;
                    text.extend_from_slice(&new[j..b]);
                }
                _ => list.push((i..a, new[j..b].to_vec())),
            }
        }
        (i, j) = (a, b);
        match (old.get(i), new.get(j)) {
            (None, None) => return Some(list),
            (Some(x), Some(y)) if x == y => (i, j) = (i + 1, j + 1),
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(y) => {
                let pairs = old[i..].iter().zip(&new[j..]);
                let n = pairs
                    .take_while(|(x, y)| x != y && x.eq_ignore_ascii_case(y))
                    .count();
                let word = &new[j..j + n];
                if list.len() == MAX_GAPS {
                    return None;
                }
                match list.last_mut() {
                    // Önündeki boşluk da değiştiyse aralıklar bitişmesin.
                    Some((r, text)) if r.end == i => {
                        r.end = i + n;
                        text.extend_from_slice(word);
                    }
                    _ => list.push((i..i + n, word.to_vec())),
                }
                (i, j) = (i + n, j + n);
            }
            _ => return None,
        }
    }
}

pub(crate) fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C)
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t')
}

/// Boşluğun atlanmış hâli: bitişi ve içindeki satır sonu sayısı.
fn skip_ws(b: &[u8], mut i: usize) -> (usize, usize) {
    let mut lines = 0;
    while let Some(&c) = b.get(i).filter(|c| is_ws(**c)) {
        lines += usize::from(c == b'\n');
        i += 1;
    }
    (i, lines)
}

fn starts_with_ci(b: &[u8], word: &[u8]) -> bool {
    b.get(..word.len()).is_some_and(|x| x.eq_ignore_ascii_case(word))
}

fn find(b: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    memchr::memmem::find(b.get(from..)?, what).map(|i| from + i)
}

/// Satırın sonu (satır sonu karakterleri hariç).
fn line_end(b: &[u8], from: usize) -> usize {
    let end = memchr::memchr(b'\n', &b[from..]).map_or(b.len(), |i| from + i);
    end - usize::from(end > from && b[end - 1] == b'\r')
}

/// Ters bölü kaçışlı tırnaklı metnin sonu. Satır atlamaz (kaçışlı satır sonu dışında).
fn quoted_end(b: &[u8], start: usize) -> Result<usize, Error> {
    let mut i = start + 1;
    while let Some(&c) = b.get(i) {
        match c {
            _ if c == b[start] => return Ok(i + 1),
            b'\\' if b.get(i + 1) == Some(&b'\r') && b.get(i + 2) == Some(&b'\n') => i += 3,
            b'\\' => i += 2,
            b'\n' => break,
            _ => i += 1,
        }
    }
    Err((start, UNTERMINATED))
}

const UNTERMINATED: Cause = ("metin kapatılmamış", "unterminated string");
const OPEN_COMMENT: Cause = ("yorum kapatılmamış", "unterminated comment");
