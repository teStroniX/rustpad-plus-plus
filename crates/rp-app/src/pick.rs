//! Komut paleti ve diğer aranabilir listelerin modeli.
use crate::commands::{COMMANDS, Cmd};
use crate::documents::{DocId, Document, Goto, eol_name};
use crate::fuzzy;
use crate::i18n::{Lang, T, fill, number};
use crate::quick_open::Source;
use crate::scm::Act;
use crate::settings::ThemePref;
use crate::terminal::Terminal;
use rp_syntax::Language;
use rp_text::{Encoding, Eol};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Commands,
    Language,
    Reopen,
    Convert,
    Eol,
    Recent,
    Compare,
    Theme,
    Terminal,
    /// Makronun kaç kez oynatılacağı; yazılan sayı da seçenek olur.
    MacroTimes,
    /// Klasördeki dosyalar.
    Files,
    /// Belgenin ana hattı.
    Symbols,
    /// Git dalları; yazılan ad yeni dal da olabilir.
    Branches,
    /// Kod parçacıkları.
    Snippets,
}

#[derive(Clone, Debug)]
pub enum PickAction {
    Run(Cmd),
    Language(Language),
    Reopen(Encoding),
    Convert(Encoding, bool),
    Eol(Eol),
    Theme(ThemePref),
    Open(PathBuf),
    Compare(DocId),
    CompareFile,
    Terminal(Terminal, PathBuf),
    /// `None`: belgenin sonuna kadar.
    Macro(Option<usize>),
    OpenAt(PathBuf, Option<Goto>),
    Symbol(std::ops::Range<usize>, usize),
    /// Kalıbın metni.
    Snippet(String),
    Git(crate::scm::Act),
}

pub struct Item {
    pub label: String,
    pub detail: String,
    /// Aramada da eşleşen ikinci ad (diğer dildeki karşılığı).
    alias: String,
    pub current: bool,
    pub action: PickAction,
}

impl Item {
    pub fn new(label: String, action: PickAction) -> Self {
        Self {
            label,
            detail: String::new(),
            alias: String::new(),
            current: false,
            action,
        }
    }
    pub fn detail(self, detail: String) -> Self {
        Self { detail, ..self }
    }
}

pub struct Pick {
    pub kind: PickKind,
    pub query: String,
    pub selected: usize,
    pub items: Vec<Item>,
    /// Puana göre sıralı `items` indeksleri.
    pub shown: Vec<usize>,
    /// Seçili satır görünür yapılsın.
    pub scroll: bool,
    /// Yazılan sayıdan üretilen satırın kalıbı.
    times: Option<&'static str>,
    /// Yazılan addan dal üreten satırın kalıbı; satır hep sondadır.
    pub create: Option<&'static str>,
    /// Satırlar her sorguda buradan üretilir.
    pub source: Option<Source>,
}

/// Sık kullanılan kodlamalar.
pub fn encodings() -> Vec<(&'static str, Encoding, bool)> {
    use encoding_rs::*;
    vec![
        ("UTF-8", UTF_8, false),
        ("UTF-8 BOM", UTF_8, true),
        ("UTF-16 LE", UTF_16LE, true),
        ("UTF-16 BE", UTF_16BE, true),
        ("Windows-1254 (Türkçe)", WINDOWS_1254, false),
        ("Windows-1252 (Batı Avrupa)", WINDOWS_1252, false),
        ("Windows-1250 (Orta Avrupa)", WINDOWS_1250, false),
        ("Windows-1251 (Kiril)", WINDOWS_1251, false),
        ("Windows-1253 (Yunan)", WINDOWS_1253, false),
        ("Windows-1255 (İbrani)", WINDOWS_1255, false),
        ("Windows-1256 (Arap)", WINDOWS_1256, false),
        ("Windows-1257 (Baltık)", WINDOWS_1257, false),
        ("Windows-1258 (Vietnam)", WINDOWS_1258, false),
        ("ISO-8859-2", ISO_8859_2, false),
        ("ISO-8859-15", ISO_8859_15, false),
        ("KOI8-R", KOI8_R, false),
        ("IBM866", IBM866, false),
        ("Shift_JIS", SHIFT_JIS, false),
        ("EUC-JP", EUC_JP, false),
        ("GB18030", GB18030, false),
        ("Big5", BIG5, false),
        ("EUC-KR", EUC_KR, false),
    ]
}

/// Durum çubuğunda gösterilecek kısa ad.
pub fn encoding_name(e: Encoding, bom: bool) -> String {
    match (e.name(), bom) {
        ("UTF-8", true) => "UTF-8 BOM".into(),
        ("UTF-16LE", _) => "UTF-16 LE".into(),
        ("UTF-16BE", _) => "UTF-16 BE".into(),
        (n, _) => n.replace("windows-", "Windows-"),
    }
}

impl Pick {
    pub fn new(kind: PickKind, lang: Lang, doc: Option<&Document>, recent: &[String]) -> Self {
        let item = |label: String, action, current| Item {
            current,
            ..Item::new(label, action)
        };
        let fmt = doc.map(|d| d.format);
        let items = match kind {
            PickKind::Commands => COMMANDS
                .iter()
                .filter(|d| d.cmd != Cmd::Palette)
                .map(|d| Item {
                    label: lang.t(d.name).trim_end_matches('…').to_owned(),
                    detail: d.shortcut_text(),
                    alias: lang.other().t(d.name).to_owned(),
                    current: false,
                    action: PickAction::Run(d.cmd),
                })
                .collect(),
            PickKind::Language => rp_syntax::languages()
                .iter()
                .map(|l| {
                    let current = doc.is_some_and(|d| d.hl.language().name == l.name);
                    let mut i = item(l.name.to_owned(), PickAction::Language(*l), current);
                    if l.name == rp_syntax::PLAIN_TEXT.name {
                        i.alias = std::mem::replace(&mut i.label, lang.t(T::PlainText).to_owned());
                    }
                    i
                })
                .collect(),
            PickKind::Reopen => encodings()
                .into_iter()
                .filter(|(n, ..)| *n != "UTF-8 BOM")
                .map(|(n, e, _)| {
                    item(
                        n.to_owned(),
                        PickAction::Reopen(e),
                        fmt.is_some_and(|f| f.encoding == e),
                    )
                })
                .collect(),
            PickKind::Convert => encodings()
                .into_iter()
                .map(|(n, e, bom)| {
                    item(
                        n.to_owned(),
                        PickAction::Convert(e, bom),
                        fmt.is_some_and(|f| f.encoding == e && f.bom == bom),
                    )
                })
                .collect(),
            PickKind::Eol => [(Eol::CrLf, T::EolCrLf), (Eol::Lf, T::EolLf), (Eol::Cr, T::EolCr)]
                .into_iter()
                .map(|(e, t)| {
                    let mut i = item(
                        lang.t(t).to_owned(),
                        PickAction::Eol(e),
                        fmt.is_some_and(|f| f.eol == e),
                    );
                    i.detail = eol_name(e).to_owned();
                    i
                })
                .collect(),
            PickKind::Recent => recent
                .iter()
                .map(|r| {
                    let p = PathBuf::from(r);
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
                    let mut i = item(
                        name.unwrap_or_else(|| r.clone()),
                        PickAction::Open(p.clone()),
                        false,
                    );
                    i.detail = p
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    i.alias = r.clone();
                    i
                })
                .collect(),
            // Belgeleri bilen uygulama kurar.
            PickKind::Compare
            | PickKind::Theme
            | PickKind::Terminal
            | PickKind::MacroTimes
            | PickKind::Files
            | PickKind::Symbols
            | PickKind::Snippets
            | PickKind::Branches => vec![],
        };
        Self::from_items(kind, items)
    }
    pub fn from_items(kind: PickKind, items: Vec<Item>) -> Self {
        let mut p = Self {
            kind,
            query: String::new(),
            selected: 0,
            items,
            shown: vec![],
            scroll: true,
            times: None,
            source: None,
            create: None,
        };
        p.filter();
        p.selected = p.shown.iter().position(|&i| p.items[i].current).unwrap_or(0);
        p
    }
    pub fn files(source: Source) -> Self {
        let mut p = Self::from_items(PickKind::Files, vec![]);
        p.source = Some(source);
        p.filter();
        p
    }
    /// Kaynak değişti; seçim yerinde kalır.
    pub fn refresh(&mut self) {
        let (at, scroll) = (self.selected, self.scroll);
        self.filter();
        self.selected = at.min(self.shown.len().saturating_sub(1));
        self.scroll = scroll;
    }
    pub fn macro_times(lang: Lang) -> Self {
        let times = lang.t(T::MacroTimes);
        let item = |n: usize| Item::new(fill(times, &[&number(n)]), PickAction::Macro(Some(n)));
        let end = Item::new(lang.t(T::MacroToEnd).to_owned(), PickAction::Macro(None));
        let mut p = Self::from_items(PickKind::MacroTimes, vec![end, item(10), item(100), item(1000)]);
        p.times = Some(times);
        p
    }
    pub fn filter(&mut self) {
        if let Some(s) = &self.source {
            self.items = s.find(&self.query);
            self.shown = (0..self.items.len()).collect();
            (self.selected, self.scroll) = (0, true);
            return;
        }
        if let (Some(times), Ok(n @ 1..)) = (self.times, self.query.trim().parse::<usize>()) {
            // Yazılan sayı hep son satırdadır.
            self.items.truncate(4);
            let label = fill(times, &[&number(n)]);
            self.items.push(Item::new(label, PickAction::Macro(Some(n))));
            (self.shown, self.selected, self.scroll) = (vec![4], 0, true);
            return;
        }
        self.items
            .retain(|i| !matches!(i.action, PickAction::Git(Act::Create(_))));
        let mut scored: Vec<(i32, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                let main = fuzzy::score(&self.query, &it.label);
                let alias = fuzzy::score(&self.query, &it.alias).map(|s| s - 20);
                Some((-main.max(alias)?, i))
            })
            .collect();
        if !self.query.trim().is_empty() {
            scored.sort();
        }
        self.shown = scored.into_iter().map(|s| s.1).collect();
        // Dal adında boşluk olamaz.
        let name = self.query.split_whitespace().collect::<Vec<_>>().join("-");
        if let Some(create) = self.create.filter(|_| !name.is_empty())
            && !self.items.iter().any(|i| i.label == name)
        {
            self.shown.push(self.items.len());
            let act = PickAction::Git(Act::Create(name.clone()));
            self.items.push(Item::new(fill(create, &[&name]), act));
        }
        self.selected = 0;
        self.scroll = true;
    }
    pub fn step(&mut self, delta: isize) {
        let n = self.shown.len() as isize;
        if n > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
            self.scroll = true;
        }
    }
    pub fn action(&self) -> Option<PickAction> {
        Some(self.items[*self.shown.get(self.selected)?].action.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_covers_every_command_in_both_languages() {
        for d in COMMANDS.iter().filter(|d| d.cmd != Cmd::Palette) {
            let mut p = Pick::new(PickKind::Commands, Lang::Tr, None, &[]);
            assert_eq!(p.shown.len(), COMMANDS.len() - 1);
            for lang in [Lang::Tr, Lang::En] {
                p.query = lang.t(d.name).trim_end_matches('…').to_owned();
                p.filter();
                assert!(
                    p.shown
                        .iter()
                        .any(|&i| matches!(p.items[i].action, PickAction::Run(c) if c == d.cmd))
                );
            }
        }
    }

    #[test]
    fn selection_wraps() {
        let mut p = Pick::new(PickKind::Eol, Lang::En, None, &[]);
        p.step(-1);
        assert_eq!(p.selected, 2);
        p.step(1);
        assert_eq!(p.selected, 0);
        p.query = "zzz".into();
        p.filter();
        p.step(1);
        assert!(p.action().is_none());
    }
}
