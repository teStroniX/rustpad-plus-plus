//! Kod parçacıkları: kısa ad Tab ile hazır kalıba açılır, Tab boş yerler arasında gezdirir.
//!
//! Kalıptaki `$1`, `${1:ad}` doldurulacak yerlerdir; aynı numaralılar birlikte yazılır. `$0` en
//! son gidilen yerdir. Kullanıcının kalıpları `snippets.toml` dosyasında durur.
mod builtin;

use crate::app::{App, memory_eol};
use crate::commands::Cmd;
use crate::complete::prefix_at;
use crate::documents::DocId;
use crate::i18n::T;
use crate::pick::{Item, Pick, PickAction, PickKind};
use crate::settings::{self, Problem};
use crate::ui::settings_page::Page;
use egui::{Key, Modifiers, Ui};
use rp_editor::EditSpan;
use rp_text::{Edit, Selection};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub name: String,
    /// Boşsa her dilde geçerlidir.
    pub language: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub snippet: Vec<Snippet>,
}

/// Açılmış kalıptaki yerler.
#[derive(Debug, PartialEq, Eq)]
struct Template {
    text: String,
    /// Gidiş sırasıyla; her yerin bir ya da daha çok karşılığı vardır.
    stops: Vec<Vec<Range<usize>>>,
}

/// Doldurulmakta olan kalıp.
struct Session {
    doc: DocId,
    pane: usize,
    whole: Range<usize>,
    stops: Vec<Vec<Range<usize>>>,
    at: usize,
}

#[derive(Default)]
pub struct Snippets {
    pub own: Own,
    saved: Own,
    file: PathBuf,
    writable: bool,
    session: Option<Session>,
    /// Son karede bu bölmenin editörü odaktaydı.
    pub focused: Option<usize>,
}

/// Dilin hazır kalıpları.
pub fn ready_made() -> impl Iterator<Item = (&'static [&'static str], &'static str, &'static str)> {
    let groups = builtin::GROUPS.iter();
    groups.flat_map(|(langs, list)| list.iter().map(move |(name, text)| (*langs, *name, *text)))
}

/// Ad, yazılan sözcükle eşleşebilmelidir: harf, rakam ve alt çizgi.
pub fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .take(40)
        .collect()
}

/// Metni kalıpta olduğu gibi çıkacak biçimde yazar.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Snippets {
    pub fn load(file: PathBuf) -> (Self, Option<Problem>) {
        let l = settings::load::<Own>(&file);
        let s = Self {
            saved: l.value.clone(),
            own: l.value,
            file,
            writable: l.writable,
            ..Default::default()
        };
        (s, l.problem)
    }

    /// Dilde geçerli kalıplar; kullanıcınınkiler önce gelir ve aynı adlı hazır olanı gizler.
    fn list(&self, language: &str, ready: bool) -> Vec<(&str, &str)> {
        let own = self.own.snippet.iter();
        let own = own.filter(|s| !s.name.is_empty() && (s.language.is_empty() || s.language == language));
        let mut out: Vec<(&str, &str)> = own.map(|s| (s.name.as_str(), s.text.as_str())).collect();
        if ready {
            for (langs, name, text) in ready_made() {
                if langs.contains(&language) && !out.iter().any(|o| o.0 == name) {
                    out.push((name, text));
                }
            }
        }
        out
    }
}

/// `$1`, `${1}`, `${1:varsayılan}`, `${1|bir,iki|}` ve `\$`. Öteki `$` işaretleri metindir.
fn parse(src: &str) -> Template {
    let mut text = String::with_capacity(src.len());
    let mut found: Vec<(u32, Range<usize>)> = vec![];
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if c == '\\' && after.starts_with(['$', '\\', '}']) {
            text.push_str(&after[..1]);
            rest = &after[1..];
            continue;
        }
        let Some((number, body, left)) = (c == '$').then(|| stop(after)).flatten() else {
            text.push(c);
            rest = after;
            continue;
        };
        let start = text.len();
        text.push_str(&body);
        found.push((number, start..text.len()));
        rest = left;
    }
    fill_mirrors(&mut text, &mut found);
    let mut numbers: Vec<u32> = found.iter().map(|f| f.0).filter(|n| *n > 0).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let of = |n: u32| -> Vec<Range<usize>> {
        let all = found.iter().filter(|f| f.0 == n);
        all.map(|f| f.1.clone()).collect()
    };
    let mut stops: Vec<_> = numbers.into_iter().map(of).collect();
    // Son yer yazılmadıysa kalıbın sonudur.
    let last = of(0).into_iter().next().unwrap_or(text.len()..text.len());
    stops.push(vec![last]);
    Template { text, stops }
}

/// `$` işaretinden sonrası: numara, varsayılan metin ve kalan.
fn stop(s: &str) -> Option<(u32, String, &str)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let Some(inner) = s.strip_prefix('{') else {
        let n = digits(s);
        return Some((s[..n].parse().ok()?, String::new(), &s[n..]));
    };
    let n = digits(inner);
    let number = inner[..n].parse().ok()?;
    let rest = &inner[n..];
    if let Some(left) = rest.strip_prefix('}') {
        return Some((number, String::new(), left));
    }
    if let Some(list) = rest.strip_prefix('|') {
        let (list, left) = list.split_once("|}")?;
        let first = list.split(',').next().unwrap_or_default();
        return Some((number, first.to_owned(), left));
    }
    let body = rest.strip_prefix(':')?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '}' => return Some((number, out, &body[i + 1..])),
            '\\' if body[i + 1..].starts_with(['$', '\\', '}']) => out.extend(chars.next().map(|c| c.1)),
            _ => out.push(c),
        }
    }
    None
}

/// Aynı numaralı boş yerler, varsayılanı olanın metnini alır.
fn fill_mirrors(text: &mut String, found: &mut [(u32, Range<usize>)]) {
    for i in 0..found.len() {
        let (n, r) = found[i].clone();
        if n == 0 || !r.is_empty() {
            continue;
        }
        let Some(with) = found.iter().find(|f| f.0 == n && !f.1.is_empty()) else {
            continue;
        };
        let with = text[with.1.clone()].to_owned();
        text.insert_str(r.start, &with);
        found[i].1.end += with.len();
        for (k, f) in found.iter_mut().enumerate() {
            if k != i && (f.1.start > r.start || (f.1.start == r.start && k > i)) {
                f.1.start += with.len();
                f.1.end += with.len();
            }
        }
    }
}

/// Konumu düzenlemelerin ardına taşır. `after`: tam konuma eklenen metnin sonrasına geçer.
fn moved(pos: usize, spans: &[EditSpan], after: bool) -> usize {
    let mut delta = 0isize;
    for e in spans {
        let r = &e.range;
        if r.start > pos || (r.start == pos && !(r.is_empty() && after)) {
            break;
        }
        if r.end > pos {
            let to = r.start as isize + delta;
            return to as usize + if after { e.inserted } else { 0 };
        }
        delta += e.inserted as isize - r.len() as isize;
    }
    (pos as isize + delta) as usize
}

impl App {
    fn snippets_on(&self) -> bool {
        // Makro, kalıbın yerlerini bilmediğinden kayıtta kalıp açılmaz.
        self.macros.recording.is_none() && self.macros.playing.is_none()
    }

    /// Yazılan sözcükle başlayan kalıplar; tam eşleşen önce.
    pub fn snippets_for(&self, language: &str, prefix: &str) -> Vec<String> {
        if !self.snippets_on() || prefix.is_empty() {
            return vec![];
        }
        let list = self.snippets.list(language, self.settings.ready_snippets);
        let mut names: Vec<_> = list
            .iter()
            .map(|s| s.0)
            .filter(|n| n.starts_with(prefix))
            .collect();
        names.sort_unstable_by_key(|n| (*n != prefix, *n));
        names.dedup();
        names.into_iter().map(str::to_owned).collect()
    }

    fn snippet_text(&self, language: &str, name: &str) -> Option<String> {
        let list = self.snippets.list(language, self.settings.ready_snippets);
        list.iter().find(|s| s.0 == name).map(|s| s.1.to_owned())
    }

    /// Etkin görünümde `range` yerine adı verilen kalıbı açar.
    pub fn expand_named(&mut self, range: Range<usize>, name: &str) {
        let language = self.ws.active_doc().map(|d| d.hl.language().name);
        if let Some(text) = language.and_then(|l| self.snippet_text(l, name)) {
            self.expand(range, &text);
        }
    }

    /// Seçimin yerine kalıbı açar.
    pub fn insert_snippet(&mut self, text: &str) {
        let Some(tab) = self.ws.active_tab() else { return };
        self.expand(tab.view.primary().range(), text);
    }

    fn expand(&mut self, range: Range<usize>, text: &str) {
        let Some(d) = self.ws.active_doc() else { return };
        let (id, pane, s) = (d.id, self.ws.focused, d.buffer.snapshot());
        // Sonraki satırlar, açıldığı satırın girintisini alır.
        let line = s.line_start(s.line_of(range.start)).unwrap_or(range.start);
        let before = s.read(line..range.start.min(line + 1000));
        let n = before.iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
        let indent = String::from_utf8_lossy(&before[..n]).into_owned();
        let eol = match memory_eol(d.format.eol) {
            rp_text::Eol::CrLf => "\r\n",
            _ => "\n",
        };
        let unit = if self.settings.insert_spaces {
            " ".repeat(self.settings.tab_width)
        } else {
            "\t".into()
        };
        let text = text.replace("\r\n", "\n").replace('\t', &unit);
        let t = parse(&text.replace('\n', &format!("{eol}{indent}")));
        let at = range.start;
        let place = |r: &Range<usize>| at + r.start..at + r.end;
        let stops: Vec<Vec<_>> = t.stops.iter().map(|s| s.iter().map(place).collect()).collect();
        let edit = Edit {
            range,
            insert: t.text.clone().into_bytes(),
        };
        self.snippets.session = None;
        if !self.apply_edits(&[edit], select(&stops[0])) {
            return;
        }
        if stops.len() > 1 {
            self.snippets.session = Some(Session {
                doc: id,
                pane,
                whole: at..at + t.text.len(),
                stops,
                at: 0,
            });
        }
        self.focus_editor = true;
    }

    /// Belge düzenlendi: doldurulan yer genişler, ötekiler kayar.
    pub fn move_snippet(&mut self, doc: DocId, steps: &[Vec<EditSpan>]) {
        let Some(s) = self.snippets.session.as_mut().filter(|s| s.doc == doc) else {
            return;
        };
        for spans in steps {
            // Kalıbın tamamı silindi ya da geri alındı.
            let gone = |e: &EditSpan| {
                !e.range.is_empty() && e.range.start <= s.whole.start && e.range.end >= s.whole.end
            };
            if spans.iter().any(gone) {
                self.snippets.session = None;
                return;
            }
            let whole = &mut s.whole;
            *whole = moved(whole.start, spans, false)..moved(whole.end, spans, true);
            for (i, r) in s.stops.iter_mut().enumerate() {
                let active = i == s.at;
                for r in r {
                    let start = moved(r.start, spans, !active);
                    *r = start..moved(r.end, spans, active || r.start == r.end).max(start);
                }
            }
        }
    }

    /// Tab ve Shift+Tab yerler arasında gezer, Esc bitirir; kalıp adının ardında Tab onu açar.
    pub fn snippet_keys(&mut self, ui: &Ui, pane: usize) {
        if self.completion.is_shown() || self.snippets.focused != Some(pane) || !self.snippets_on() {
            return;
        }
        let tab = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
        let Some((tab, d)) = tab.and_then(|t| Some((t, self.ws.docs.get(&t.doc)?))) else {
            return;
        };
        let head = tab.view.primary().head;
        let inside =
            |s: &Session| s.doc == d.id && s.pane == pane && (s.whole.start..=s.whole.end).contains(&head);
        if self.snippets.session.as_ref().is_some_and(|s| !inside(s)) {
            self.snippets.session = None;
        }
        let press = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        if let Some(s) = &mut self.snippets.session {
            // Shift daha belirli olduğundan önce sorulur.
            let step = if press(Modifiers::SHIFT, Key::Tab) {
                s.at.checked_sub(1)
            } else if press(Modifiers::NONE, Key::Tab) {
                Some(s.at + 1)
            } else {
                if press(Modifiers::NONE, Key::Escape) {
                    self.snippets.session = None;
                }
                return;
            };
            let Some(to) = step else { return };
            s.at = to;
            let selections = select(&s.stops[to]);
            if to + 1 == s.stops.len() {
                self.snippets.session = None;
            }
            let pane = &mut self.ws.panes[pane];
            pane.tabs[pane.active].view.set_selections(selections);
            return;
        }
        let one = tab.view.selections().len() == 1 && tab.view.primary().is_empty();
        let plain = |i: &egui::InputState| i.key_pressed(Key::Tab) && i.modifiers.is_none();
        if !one || d.read_only() || tab.filter.is_some() || !ui.input(plain) {
            return;
        }
        let s = d.buffer.snapshot();
        let (start, word) = prefix_at(&s, head);
        let language = d.hl.language().name;
        let after = s.read(head..(head + 1).min(s.len())).first().copied();
        let inside = after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80);
        if word.is_empty() || inside {
            return;
        }
        if let Some(text) = self.snippet_text(language, &word) {
            press(Modifiers::NONE, Key::Tab);
            self.ws.focused = pane;
            self.expand(start..head, &text);
        }
    }

    /// Dilin kalıpları arasından seçtirir.
    pub fn open_snippets(&mut self) {
        let Some(d) = self.ws.active_doc() else { return };
        let list = self
            .snippets
            .list(d.hl.language().name, self.settings.ready_snippets);
        let items = list.into_iter().map(|(name, text)| {
            let first = parse(text.lines().next().unwrap_or_default()).text;
            Item::new(name.to_owned(), PickAction::Snippet(text.to_owned())).detail(first)
        });
        let mut items: Vec<_> = items.collect();
        items.push(Item::new(
            self.t(T::SnippetEdit).to_owned(),
            PickAction::Run(Cmd::EditSnippets),
        ));
        self.pick = Some(Pick::from_items(PickKind::Snippets, items));
    }

    /// Kalıplar sayfasını açar; seçili metin varsa ondan yeni bir kalıp başlatır.
    pub fn edit_snippets(&mut self) {
        let text = self.ws.active().and_then(|(t, d)| {
            let r = t.view.primary().range();
            let small = !r.is_empty() && r.len() < 64 << 10;
            small.then(|| String::from_utf8_lossy(&d.buffer.snapshot().read(r)).replace("\r\n", "\n"))
        });
        if let Some(t) = text {
            self.new_snippet(&escape(&t));
        }
        self.open_settings(Page::Snippets);
    }

    pub fn new_snippet(&mut self, text: &str) {
        let d = self.ws.active_doc();
        let language = d.map_or(rp_syntax::PLAIN_TEXT.name, |d| d.hl.language().name);
        let new = Snippet {
            language: language.to_owned(),
            text: text.to_owned(),
            ..Default::default()
        };
        self.snippets.own.snippet.insert(0, new);
    }

    /// Değiştiyse kaydeder.
    pub fn save_snippets(&mut self) {
        let s = &mut self.snippets;
        if s.own == s.saved {
            return;
        }
        s.saved = s.own.clone();
        // Henüz doldurulmamış satır dosyaya yazılmaz.
        let mut out = s.own.clone();
        out.snippet.retain(|s| !s.name.is_empty() || !s.text.is_empty());
        if s.writable
            && let Err(e) = settings::save(&s.file, &out)
        {
            let text = crate::i18n::fill(self.t(T::SettingsUnreadable), &[&e.to_string()]);
            self.toasts.error(text);
        }
    }

    #[cfg(test)]
    pub fn is_filling_snippet(&self) -> bool {
        self.snippets.session.is_some()
    }
}

fn select(stops: &[Range<usize>]) -> Vec<Selection> {
    let one = |r: &Range<usize>| Selection {
        anchor: r.start,
        head: r.end,
    };
    stops.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_are_ordered_and_mirrored() {
        let t = parse("for (let $1 = 0; ${1:i} < ${2:n}; $1++) {\n\t$0\n}");
        assert_eq!(t.text, "for (let i = 0; i < n; i++) {\n\t\n}");
        let words: Vec<Vec<&str>> = t
            .stops
            .iter()
            .map(|s| s.iter().map(|r| &t.text[r.clone()]).collect())
            .collect();
        assert_eq!(words, [vec!["i", "i", "i"], vec!["n"], vec![""]]);
        assert_eq!(t.stops[2], vec![31..31]);
        // Yan yana iki yer sırasını korur.
        let t = parse("$1$2 ${2:b}${1:a}");
        assert_eq!((t.text.as_str(), &t.stops[0]), ("ab ba", &vec![0..1, 4..5]));
    }

    #[test]
    fn other_dollars_are_text() {
        for (from, to) in [
            (r"\$1 ${ad} $ad $ ${1:a\}b}", "$1 ${ad} $ad $ a}b"),
            ("${1|bir,iki|}", "bir"),
            ("${1:yarım", "${1:yarım"),
            (r"C:\klasör\\n", r"C:\klasör\n"),
        ] {
            assert_eq!(parse(from).text, to, "{from}");
        }
        let any = "fiyat $5, \\ ve ${x}";
        assert_eq!(parse(&escape(any)).text, any);
    }

    #[test]
    fn positions_follow_edits() {
        let span = |range: Range<usize>, inserted| EditSpan {
            range,
            inserted,
            ends_line: false,
        };
        // Yere yazmak onu genişletir.
        let typed = [span(4..4, 3)];
        assert_eq!((moved(4, &typed, false), moved(4, &typed, true)), (4, 7));
        let over = [span(4..6, 1)];
        assert_eq!((moved(4, &over, false), moved(6, &over, true)), (4, 5));
        let twice = [span(1..2, 3), span(8..9, 3)];
        assert_eq!((moved(8, &twice, false), moved(9, &twice, true)), (10, 13));
    }

    #[test]
    fn ready_made_snippets_are_sound() {
        let languages: Vec<_> = rp_syntax::languages().iter().map(|l| l.name).collect();
        let mut seen = std::collections::HashSet::new();
        for (langs, name, text) in ready_made() {
            assert_eq!(clean_name(name), name);
            for l in langs {
                assert!(languages.contains(l), "{l}");
                assert!(seen.insert((*l, name)), "{l} {name}");
            }
            let t = parse(text);
            assert!(
                !t.text.contains('$') || langs.contains(&"PowerShell"),
                "{name}: {}",
                t.text
            );
            assert!(t.stops.len() > 1, "{name}");
        }
    }
}
