//! Sorguyu derlenmiş desene çevirir.
use crate::Query;
use crate::error::{PatternError, Text};
use regex_automata::meta;
use regex_syntax::hir::{Capture, Class, ClassUnicode, ClassUnicodeRange, Hir, HirKind, Look, Repetition};
use regex_syntax::{ast, hir};

/// Derlenmiş NFA üst sınırı.
const NFA_LIMIT: usize = 10 << 20;
const TURKISH_I: [char; 4] = ['i', 'I', 'İ', 'ı'];

#[derive(Clone)]
pub(crate) struct Compiled {
    pub re: meta::Regex,
    pub literal: bool,
    /// Düz metinde sözcük sınırı elle denetlenir; Unicode `\b` Türkçe metinde hızlı motoru
    /// devre dışı bırakır.
    pub check_word: bool,
    /// En uzun eşleşme; sınırsızsa `None`.
    pub max_len: Option<usize>,
    /// Eşleşme `\n` içerebilir mi?
    pub multi_line: bool,
}

impl Compiled {
    pub fn new(q: &Query) -> Result<Self, PatternError> {
        if q.pattern.is_empty() {
            return Err(plain(("aranacak metin boş", "search text is empty")));
        }
        let pattern = if q.regex {
            q.pattern.clone()
        } else {
            regex_syntax::escape(&q.pattern)
        };
        let mut hir = regex_syntax::ParserBuilder::new()
            .utf8(false)
            .multi_line(true)
            .crlf(true)
            .case_insensitive(!q.case_sensitive)
            .build()
            .parse(&pattern)
            .map_err(|e| syntax_error(&e))?;
        if !q.case_sensitive {
            hir = fold_turkish(hir);
        }
        let max_len = hir.properties().maximum_len();
        let multi_line = may_contain_newline(&hir);
        if q.regex && q.whole_word {
            // Sınır yalnızca eşleşmenin ucu sözcük karakteriyse aranır; böylece `C\+\+` de çalışır.
            let edge = |half| Hir::alternation(vec![Hir::look(Look::WordUnicode), Hir::look(half)]);
            hir = Hir::concat(vec![
                edge(Look::WordStartHalfUnicode),
                hir,
                edge(Look::WordEndHalfUnicode),
            ]);
        }
        let config = meta::Config::new()
            .utf8_empty(false)
            .nfa_size_limit(Some(NFA_LIMIT))
            .hybrid_cache_capacity(4 << 20);
        let re = meta::Builder::new()
            .configure(config)
            .build_from_hir(&hir)
            .map_err(|e| match e.size_limit() {
                Some(_) => plain((
                    "ifade çok büyük, derlenmiş boyut sınırı aşıldı",
                    "pattern is too large, compiled size limit exceeded",
                )),
                None => plain(("ifade derlenemedi", "pattern could not be compiled")),
            })?;
        Ok(Self {
            re,
            literal: !q.regex,
            check_word: !q.regex && q.whole_word,
            max_len,
            multi_line,
        })
    }
}

/// Harf duyarsız ağaçta `i`, `I`, `İ`, `ı` harflerini eş sayar.
fn fold_turkish(h: Hir) -> Hir {
    match h.into_kind() {
        HirKind::Empty => Hir::empty(),
        HirKind::Look(l) => Hir::look(l),
        HirKind::Literal(l) => fold_literal(&l.0),
        HirKind::Class(Class::Unicode(mut c)) => {
            let has = |x: char| c.ranges().iter().any(|r| r.start() <= x && x <= r.end());
            // `[^i]` gibi olumsuz sınıfa İ/ı üzerinden `i` eklenmemeli.
            let negated = has('\u{10FFFF}');
            if (has('i') && has('I')) || (!negated && (has('İ') || has('ı'))) {
                c.union(&turkish_class());
            }
            Hir::class(Class::Unicode(c))
        }
        HirKind::Class(c) => Hir::class(c),
        HirKind::Repetition(r) => Hir::repetition(Repetition {
            sub: Box::new(fold_turkish(*r.sub)),
            ..r
        }),
        HirKind::Capture(c) => Hir::capture(Capture {
            sub: Box::new(fold_turkish(*c.sub)),
            ..c
        }),
        HirKind::Concat(v) => Hir::concat(v.into_iter().map(fold_turkish).collect()),
        HirKind::Alternation(v) => Hir::alternation(v.into_iter().map(fold_turkish).collect()),
    }
}

fn turkish_class() -> ClassUnicode {
    ClassUnicode::new(TURKISH_I.map(|c| ClassUnicodeRange::new(c, c)))
}

fn fold_literal(bytes: &[u8]) -> Hir {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Hir::literal(bytes);
    };
    let mut parts = vec![];
    let mut rest = text;
    while let Some(i) = rest.find(TURKISH_I) {
        parts.push(Hir::literal(&rest.as_bytes()[..i]));
        parts.push(Hir::class(Class::Unicode(turkish_class())));
        rest = &rest[i + rest[i..].chars().next().map_or(1, char::len_utf8)..];
    }
    parts.push(Hir::literal(rest.as_bytes()));
    Hir::concat(parts)
}

fn may_contain_newline(h: &Hir) -> bool {
    match h.kind() {
        HirKind::Empty | HirKind::Look(_) => false,
        HirKind::Literal(l) => l.0.contains(&b'\n'),
        HirKind::Class(Class::Unicode(c)) => c.ranges().iter().any(|r| r.start() <= '\n' && '\n' <= r.end()),
        HirKind::Class(Class::Bytes(c)) => c.ranges().iter().any(|r| r.start() <= b'\n' && b'\n' <= r.end()),
        HirKind::Repetition(r) => may_contain_newline(&r.sub),
        HirKind::Capture(c) => may_contain_newline(&c.sub),
        HirKind::Concat(v) | HirKind::Alternation(v) => v.iter().any(may_contain_newline),
    }
}

fn syntax_error(e: &regex_syntax::Error) -> PatternError {
    let (cause, column) = match e {
        regex_syntax::Error::Parse(e) => (ast_message(e.kind()), e.span().start.column),
        regex_syntax::Error::Translate(e) => (hir_message(e.kind()), e.span().start.column),
        _ => return plain(UNPARSED),
    };
    PatternError {
        column: Some(column),
        cause,
    }
}

const UNPARSED: Text = ("ifade çözümlenemedi", "pattern could not be parsed");

fn plain(cause: Text) -> PatternError {
    PatternError { column: None, cause }
}

fn ast_message(k: &ast::ErrorKind) -> Text {
    use ast::ErrorKind::*;
    match k {
        ClassUnclosed => ("köşeli parantez kapatılmamış", "unclosed character class"),
        ClassRangeInvalid => (
            "karakter aralığının başı sonundan büyük",
            "character range is out of order",
        ),
        ClassEscapeInvalid | ClassRangeLiteral => (
            "köşeli parantez içinde geçersiz öğe",
            "invalid item in character class",
        ),
        DecimalEmpty | DecimalInvalid => ("geçersiz sayı", "invalid number"),
        EscapeHexEmpty | EscapeHexInvalid | EscapeHexInvalidDigit => (
            "geçersiz onaltılık karakter kodu",
            "invalid hexadecimal character code",
        ),
        EscapeUnexpectedEof => (
            "ifade ters eğik çizgiyle bitemez",
            "pattern cannot end with a backslash",
        ),
        EscapeUnrecognized => ("bilinmeyen kaçış dizisi", "unknown escape sequence"),
        FlagDanglingNegation
        | FlagDuplicate { .. }
        | FlagRepeatedNegation { .. }
        | FlagUnexpectedEof
        | FlagUnrecognized => ("geçersiz seçenek", "invalid flag"),
        GroupNameDuplicate { .. } => ("grup adı birden çok kez kullanılmış", "duplicate group name"),
        GroupNameEmpty | GroupNameInvalid | GroupNameUnexpectedEof => {
            ("geçersiz grup adı", "invalid group name")
        }
        GroupUnclosed => ("parantez kapatılmamış", "unclosed parenthesis"),
        GroupUnopened => ("açılmamış parantez kapatılıyor", "unmatched closing parenthesis"),
        NestLimitExceeded(_) | CaptureLimitExceeded => ("ifade çok karmaşık", "pattern is too complex"),
        RepetitionCountInvalid | RepetitionCountDecimalEmpty | RepetitionCountUnclosed => {
            ("geçersiz yineleme sayısı", "invalid repetition count")
        }
        RepetitionMissing => ("yineleme işaretinden önce ifade yok", "nothing to repeat"),
        SpecialWordBoundaryUnclosed
        | SpecialWordBoundaryUnrecognized
        | SpecialWordOrRepetitionUnexpectedEof => ("geçersiz sözcük sınırı", "invalid word boundary"),
        UnicodeClassInvalid => ("geçersiz Unicode sınıfı", "invalid Unicode class"),
        UnsupportedBackreference => ("geri başvuru desteklenmiyor", "backreferences are not supported"),
        UnsupportedLookAround => (
            "ileri/geri bakış desteklenmiyor",
            "lookahead and lookbehind are not supported",
        ),
        _ => UNPARSED,
    }
}

fn hir_message(k: &hir::ErrorKind) -> Text {
    use hir::ErrorKind::*;
    match k {
        UnicodePropertyNotFound | UnicodePropertyValueNotFound | UnicodePerlClassNotFound => {
            ("bilinmeyen Unicode özelliği", "unknown Unicode property")
        }
        _ => ("ifade desteklenmiyor", "pattern is not supported"),
    }
}
