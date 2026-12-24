//! Sözcük tamamlama: açık belgelerdeki sözcükler ve dilin anahtar sözcükleri.
use crate::app::App;
use crate::documents::{DocId, DocKey, Document};
use crate::jobs::{Jobs, Msg};
use egui::{Key, Modifiers, Ui};
use rp_editor::EditorResponse;
use rp_text::{Edit, Selection, Snapshot};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Kendiliğinden açılmak için yazılması gereken harf sayısı.
const MIN_PREFIX: usize = 2;
const MIN_WORD: usize = 3;
const MAX_WORD: usize = 80;
/// İmlecin iki yanında hemen taranan bölüm.
const NEAR: usize = 128 << 10;
/// Büyük belgenin arka planda taranan bölümü.
const FAR: usize = 8 << 20;
/// Belge başına saklanan sözcük sayısı.
const MAX_WORDS: usize = 50_000;
const MAX_ITEMS: usize = 100;
/// Yarım yazılmış kalıp adları bu kadar sözcüğün ardından gelir; tam yazılan en üsttedir.
const SNIPPETS_AT: usize = 3;

type WordSet = Arc<HashSet<Box<str>>>;

/// Arka planda taranan belgenin sözcükleri.
pub struct Words {
    key: DocKey,
    set: Option<WordSet>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub text: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Keyword,
    /// Kabul edilince kalıbı açılır.
    Snippet,
}

/// Açık öneri listesi.
pub struct Popup {
    pub doc: DocId,
    pub pane: usize,
    /// Tamamlanan sözcüğün başı.
    pub start: usize,
    /// Yazılan bölüm.
    pub prefix: String,
    pub items: Vec<Suggestion>,
    pub selected: usize,
    /// Enter de kabul eder: liste elle açıldı ya da içinde gezinildi.
    pub chosen: bool,
    /// Liste açılırken imlecin çevresinde bulunan sözcükler, yakından uzağa.
    near: Vec<Box<str>>,
}

#[derive(Default)]
pub struct Completion {
    pub popup: Option<Popup>,
    words: HashMap<DocId, (DocKey, WordSet)>,
    running: bool,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Metindeki sözcükler ve yerleri. Sayıyla başlayanlar ve çok kısa ya da uzun olanlar atlanır.
fn words(text: &[u8]) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at + text[at..].iter().position(|b| is_word_byte(*b))?;
            let n = text[start..]
                .iter()
                .position(|b| !is_word_byte(*b))
                .unwrap_or(text.len() - start);
            at = start + n;
            if !(MIN_WORD..=MAX_WORD).contains(&n) || text[start].is_ascii_digit() {
                continue;
            }
            let Ok(w) = std::str::from_utf8(&text[start..at]) else {
                continue;
            };
            if w.is_ascii() || w.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Some((start, w));
            }
        }
    })
}

fn collect(s: &Snapshot) -> WordSet {
    let text = s.read(0..FAR.min(s.len()));
    let mut set = HashSet::new();
    for (_, w) in words(&text) {
        if set.len() >= MAX_WORDS {
            break;
        }
        if !set.contains(w) {
            set.insert(w.into());
        }
    }
    Arc::new(set)
}

/// İmlecin çevresindeki sözcükler, yakından uzağa; `skip` tamamlanan sözcüğün kendisidir.
fn nearby(s: &Snapshot, skip: Range<usize>) -> Vec<Box<str>> {
    let from = skip.start.saturating_sub(NEAR);
    let text = s.read(from..skip.end.saturating_add(NEAR).min(s.len()));
    // Kesilen ilk sözcük yarım olabilir.
    let cut = if from == 0 {
        0
    } else {
        text.iter().position(|b| !is_word_byte(*b)).unwrap_or(text.len())
    };
    let mut best: HashMap<&str, usize> = HashMap::new();
    for (at, w) in words(&text[cut..]) {
        let at = from + cut + at;
        if at == skip.start {
            continue;
        }
        let far = at.abs_diff(skip.start);
        best.entry(w).and_modify(|d| *d = far.min(*d)).or_insert(far);
    }
    let mut list: Vec<_> = best.into_iter().map(|(w, d)| (d, w)).collect();
    list.sort_unstable();
    list.into_iter().map(|(_, w)| w.into()).collect()
}

/// İmlecin solundaki sözcük parçası.
pub fn prefix_at(s: &Snapshot, head: usize) -> (usize, String) {
    let from = head.saturating_sub(MAX_WORD);
    let text = s.read(from..head);
    let n = text.iter().rev().take_while(|b| is_word_byte(**b)).count();
    let mut start = text.len() - n;
    // Pencere bir karakteri bölmüş olabilir.
    while start < text.len() && text[start] & 0xC0 == 0x80 {
        start += 1;
    }
    let word = String::from_utf8_lossy(&text[start..]).into_owned();
    (from + start, word)
}

fn starts_with(word: &str, prefix: &str) -> Option<bool> {
    if word.starts_with(prefix) {
        return Some(true);
    }
    let mut w = word.chars().flat_map(char::to_lowercase);
    let same = prefix
        .chars()
        .flat_map(char::to_lowercase)
        .all(|c| w.next() == Some(c));
    same.then_some(false)
}

/// Uyan öneriler: yakındakiler, anahtar sözcükler, uzaktakiler. Harf büyüklüğü tutanlar öne geçer.
fn suggest<'a>(
    prefix: &str,
    near: &'a [Box<str>],
    keywords: &[&'a str],
    far: impl Iterator<Item = &'a str>,
) -> Vec<Suggestion> {
    let mut seen = HashSet::new();
    let (mut exact, mut loose) = (vec![], vec![]);
    let mut far: Vec<_> = far.filter(|w| starts_with(w, prefix).is_some()).collect();
    far.sort_unstable();
    let all = near
        .iter()
        .map(|w| &**w)
        .chain(keywords.iter().copied())
        .chain(far);
    for w in all {
        if w == prefix || !seen.insert(w) {
            continue;
        }
        let list = match starts_with(w, prefix) {
            Some(true) => &mut exact,
            Some(false) => &mut loose,
            None => continue,
        };
        list.push(Suggestion {
            text: w.to_owned(),
            kind: if keywords.contains(&w) {
                Kind::Keyword
            } else {
                Kind::Word
            },
        });
    }
    exact.append(&mut loose);
    exact.truncate(MAX_ITEMS);
    exact
}

/// Dilin anahtar sözcükleri. SQL küçük harfle yazılıyorsa öneriler de küçük harflidir.
fn keywords(d: &Document, prefix: &str) -> Vec<&'static str> {
    let name = d.hl.language().name;
    if name == "SQL" && prefix.chars().next().is_some_and(char::is_lowercase) {
        use std::sync::LazyLock;
        static LOWER: LazyLock<Vec<String>> =
            LazyLock::new(|| rp_syntax::keywords("SQL").map(str::to_lowercase).collect());
        return LOWER.iter().map(String::as_str).collect();
    }
    rp_syntax::keywords(name).collect()
}

/// Düz yazıda liste kendiliğinden açılmaz; Ctrl+Boşluk ile açılabilir.
fn is_code(d: &Document) -> bool {
    !matches!(
        d.hl.language().name,
        "CSV"
            | "TSV"
            | "CSV (Semicolon)"
            | "CSV (Pipe)"
            | "Plain Text"
            | "Markdown"
            | "MultiMarkdown"
            | "Log"
            | "Syslog"
            | "Git Commit"
    )
}

impl Completion {
    pub fn is_shown(&self) -> bool {
        self.popup.as_ref().is_some_and(|p| !p.items.is_empty())
    }

    fn add(&mut self, w: Words) {
        self.running = false;
        if let Some(set) = w.set {
            self.words.insert(w.key.id, (w.key, set));
        }
    }

    /// Sözcükleri eskiyen bir belgeyi arka planda tarar; sırayla ilerler.
    fn scan<'a>(&mut self, jobs: &Jobs, docs: impl Iterator<Item = &'a Document>) {
        if self.running {
            return;
        }
        let stale = |d: &&Document| !d.loading && self.words.get(&d.id).map(|w| w.0) != Some(d.key());
        let Some(d) = docs.into_iter().find(stale) else {
            return;
        };
        self.running = true;
        let (key, s) = (d.key(), d.buffer.snapshot());
        jobs.spawn(
            move |_| {
                Msg::Words(Words {
                    key,
                    set: Some(collect(&s)),
                })
            },
            // Çöken tarama aynı içerikle yinelenmesin.
            move || {
                Msg::Words(Words {
                    key,
                    set: Some(Arc::default()),
                })
            },
        );
    }
}

impl App {
    pub fn on_words(&mut self, w: Words) {
        self.completion.add(w);
        self.fill_completion();
        // Liste açıkken henüz hiç taranmamış öteki belgelere geçilir.
        if self.completion.popup.is_some() {
            let known: HashSet<_> = self.completion.words.keys().copied().collect();
            let rest = self.ws.docs.values().filter(|d| !known.contains(&d.id));
            self.completion.scan(&self.jobs, rest);
        }
    }

    /// Ctrl+Boşluk: listeyi imlecin yerinde açar.
    pub fn open_completion(&mut self) {
        self.focus_editor = true;
        self.show_completion(self.ws.focused, true);
    }

    fn show_completion(&mut self, pane: usize, manual: bool) {
        self.completion.popup = None;
        let tab = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
        let Some((tab, d)) = tab.and_then(|t| Some((t, self.ws.docs.get(&t.doc)?))) else {
            return;
        };
        let head = tab.view.primary().head;
        let one = tab.view.selections().len() == 1 && tab.view.primary().is_empty();
        let locked = d.read_only() || tab.filter.is_some();
        let s = d.buffer.snapshot();
        if !one || locked || !s.index_ready() {
            return;
        }
        let (start, prefix) = prefix_at(&s, head);
        // Sözcüğün ortasına yazılırken öneri gelmez.
        let inside = s.byte_at(head).is_some_and(is_word_byte);
        let number = prefix.starts_with(|c: char| c.is_ascii_digit());
        if !manual && (prefix.chars().count() < MIN_PREFIX || inside || number || !is_code(d)) {
            return;
        }
        let mut end = head;
        while s.byte_at(end).is_some_and(is_word_byte) {
            end += 1;
        }
        self.completion.popup = Some(Popup {
            doc: d.id,
            pane,
            start,
            prefix,
            items: vec![],
            selected: 0,
            chosen: manual,
            near: nearby(&s, start..end),
        });
        let first = self.ws.docs.get(&d.id).into_iter();
        self.completion
            .words
            .retain(|id, _| self.ws.docs.contains_key(id));
        self.completion
            .scan(&self.jobs, first.chain(self.ws.docs.values()));
        self.fill_completion();
        // Elle açılan listede tek öneri varsa hemen yazılır.
        let only = self
            .completion
            .popup
            .as_ref()
            .is_some_and(|p| manual && p.items.len() == 1 && !p.prefix.is_empty());
        if only {
            self.accept_completion();
        }
    }

    /// Yazılan bölüme uyan önerileri yeniler. Hiç yoksa liste görünmez; taranan belgelerden gelebilir.
    pub fn fill_completion(&mut self) {
        let snippets = self.completion.popup.as_ref().and_then(|p| {
            let d = self.ws.docs.get(&p.doc)?;
            Some(self.snippets_for(d.hl.language().name, &p.prefix))
        });
        let Some(p) = &mut self.completion.popup else {
            return;
        };
        let Some(d) = self.ws.docs.get(&p.doc) else { return };
        let old = p.items.get(p.selected).filter(|_| p.chosen).cloned();
        let far = self.completion.words.values().flat_map(|w| w.1.iter());
        p.items = suggest(&p.prefix, &p.near, &keywords(d, &p.prefix), far.map(|w| &**w));
        for (i, text) in snippets.unwrap_or_default().into_iter().enumerate() {
            let at = if text == p.prefix {
                0
            } else {
                (SNIPPETS_AT + i).min(p.items.len())
            };
            let kind = Kind::Snippet;
            p.items.insert(at, Suggestion { text, kind });
        }
        p.selected = old
            .and_then(|o| p.items.iter().position(|i| *i == o))
            .unwrap_or(0);
    }

    /// Liste açıkken yön, Enter, Tab ve Esc tuşlarını editörden önce alır.
    pub fn completion_keys(&mut self, ui: &Ui, pane: usize) {
        let Some(p) = &mut self.completion.popup else {
            return;
        };
        if p.pane != pane || p.items.is_empty() {
            return;
        }
        let n = p.items.len();
        let press = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        for (key, step) in [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, n - 1),
            (Key::PageDown, 8.min(n - 1 - p.selected)),
            (Key::PageUp, n - 8.min(p.selected)),
        ] {
            if press(key) {
                p.selected = (p.selected + step) % n;
                p.chosen = true;
            }
        }
        let accept = press(Key::Tab) || (p.chosen && press(Key::Enter));
        if accept {
            self.accept_completion();
        } else if press(Key::Escape) {
            self.completion.popup = None;
        }
    }

    pub fn accept_completion(&mut self) {
        let Some(p) = self.completion.popup.take() else {
            return;
        };
        let Some(item) = p.items.get(p.selected) else {
            return;
        };
        let head = p.start + p.prefix.len();
        let here = self.ws.active_tab().map(|t| (t.doc, t.view.primary()));
        if self.ws.focused != p.pane || here != Some((p.doc, Selection::caret(head))) {
            return;
        }
        if item.kind == Kind::Snippet {
            let name = item.text.clone();
            return self.expand_named(p.start..head, &name);
        }
        let edit = Edit {
            range: p.start..head,
            insert: item.text.clone().into_bytes(),
        };
        let end = p.start + item.text.len();
        self.macros.record(crate::macros::Step::Complete {
            prefix: p.prefix.clone(),
            text: item.text.clone(),
        });
        self.apply_edits(&[edit], vec![Selection::caret(end)]);
        self.focus_editor = true;
    }

    /// Editör çizildikten sonra: yazılan harfe göre listeyi açar, daraltır ya da kapatır.
    pub fn track_completion(&mut self, pane: usize, id: DocId, r: &EditorResponse) {
        let open = self.completion.popup.as_ref().is_some_and(|p| p.pane == pane);
        let auto = self.settings.completion && r.typed;
        if !open && !auto {
            return;
        }
        let tab = self.ws.panes.get(pane).and_then(|p| p.tabs.get(p.active));
        let (Some(t), Some(d)) = (tab, self.ws.docs.get(&id)) else {
            self.completion.popup = None;
            return;
        };
        let (one, sel) = (t.view.selections().len() == 1, t.view.primary());
        let (start, prefix) = prefix_at(&d.buffer.snapshot(), sel.head);
        if let Some(p) = self.completion.popup.as_mut().filter(|p| p.pane == pane) {
            let same = p.doc == id && one && sel.is_empty() && start == p.start && r.focused;
            // Elle açılan liste sözcük silinse de durur; kendiliğinden açılan kısalınca kapanır.
            let long = p.chosen || prefix.chars().count() >= MIN_PREFIX;
            if same && long {
                if p.prefix != prefix {
                    p.prefix = prefix;
                    self.fill_completion();
                }
                return;
            }
            self.completion.popup = None;
        }
        if auto {
            self.show_completion(pane, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    fn snap(t: &str) -> Snapshot {
        Buffer::from_bytes(t.into()).snapshot()
    }

    #[test]
    fn words_skip_numbers_and_short_ones() {
        let found: Vec<_> = words("ab abc 12abc _x1 değer-iki x“tırnak”".as_bytes())
            .map(|w| w.1)
            .collect();
        assert_eq!(found, ["abc", "_x1", "değer", "iki"]);
    }

    #[test]
    fn nearest_words_come_first() {
        let t = "uzak_sozcuk yakin_sozcuk ya sonraki";
        let at = t.find("ya ").unwrap();
        let near = nearby(&snap(t), at..at + 2);
        assert_eq!(
            near.iter().map(|w| &**w).collect::<Vec<_>>(),
            ["sonraki", "yakin_sozcuk", "uzak_sozcuk"]
        );
    }

    #[test]
    fn matching_case_wins_and_the_typed_word_is_left_out() {
        let near: Vec<Box<str>> = ["Deger", "deger_iki", "deg"].map(Into::into).to_vec();
        let far = ["delta", "degisken", "baska"];
        let got = suggest("deg", &near, &["degree"], far.into_iter());
        let got: Vec<_> = got
            .iter()
            .map(|s| (s.text.as_str(), s.kind == Kind::Keyword))
            .collect();
        assert_eq!(
            got,
            [
                ("deger_iki", false),
                ("degree", true),
                ("degisken", false),
                ("Deger", false)
            ]
        );
    }

    #[test]
    fn prefix_is_the_word_left_of_the_caret() {
        let s = snap("a.şeker b");
        assert_eq!(prefix_at(&s, 5), (2, "şe".into()));
        assert_eq!(prefix_at(&s, 2), (2, String::new()));
        assert_eq!(prefix_at(&s, 1), (0, "a".into()));
    }
}
