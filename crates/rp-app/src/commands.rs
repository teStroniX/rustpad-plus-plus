//! Merkezi komut kaydı: menüler, kısayollar ve palet buradan beslenir.
use crate::i18n::T;
use egui::{Event, Key, Modifiers};
use rp_ops::Op;
use rp_text::Eol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    New,
    Open,
    OpenFolder,
    Recent,
    Save,
    SaveAs,
    SaveAll,
    Revert,
    CloseTab,
    CloseOthers,
    CloseAll,
    ReopenClosed,
    CopyPath,
    Reveal,
    Exit,
    /// `rp-editor` komutu.
    Edit(rp_editor::Command),
    Paste,
    Op(Op),
    Find,
    Replace,
    FindNext,
    FindPrev,
    MarkAll,
    FindInFolder,
    GoToLine,
    Palette,
    Sidebar,
    WordWrap,
    Whitespace,
    LineNumbers,
    Minimap,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Split,
    MoveToOtherView,
    FocusOtherView,
    NextTab,
    PrevTab,
    FullScreen,
    PickLanguage,
    ReopenEncoding,
    ConvertEncoding,
    Eol(Eol),
    Settings,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    Search,
    View,
    Format,
    Tools,
}

impl Menu {
    /// Menü, başlığı ve Alt ile açan harfi.
    pub const ALL: [(Menu, T, T); 6] = [
        (Menu::File, T::MenuFile, T::KeyFile),
        (Menu::Edit, T::MenuEdit, T::KeyEdit),
        (Menu::Search, T::MenuSearch, T::KeySearch),
        (Menu::View, T::MenuView, T::KeyView),
        (Menu::Format, T::MenuFormat, T::KeyFormat),
        (Menu::Tools, T::MenuTools, T::KeyTools),
    ];
}

/// Kısayolun geçerli olduğu yer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Global,
    /// Bir metin kutusu odaktayken çalışmaz; tuş kutuya kalır.
    Editor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

const fn key(key: Key) -> Chord {
    Chord {
        ctrl: false,
        shift: false,
        alt: false,
        key,
    }
}
const fn ctrl(k: Key) -> Chord {
    Chord { ctrl: true, ..key(k) }
}
const fn shift(c: Chord) -> Chord {
    Chord { shift: true, ..c }
}
const fn alt(c: Chord) -> Chord {
    Chord { alt: true, ..c }
}

impl Chord {
    pub fn matches(&self, k: Key, m: Modifiers) -> bool {
        self.key == k && self.ctrl == m.command && self.shift == m.shift && self.alt == m.alt
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(match self.key {
            Key::Plus => "+",
            Key::Minus => "-",
            Key::Comma => ",",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            k => k.name(),
        });
        s
    }
}

pub struct Def {
    pub cmd: Cmd,
    pub name: T,
    pub menu: Menu,
    /// Alt menü başlığı.
    pub sub: Option<T>,
    /// Menüde öncesine ayraç konur.
    pub sep: bool,
    pub scope: Scope,
    /// İlki menüde gösterilir.
    pub keys: &'static [Chord],
    /// Tuşu başka bileşen işliyorsa yalnızca gösterilecek metin.
    pub hint: &'static str,
}

impl Def {
    pub fn shortcut_text(&self) -> String {
        self.keys
            .first()
            .map_or_else(|| self.hint.to_owned(), Chord::text)
    }
}

const fn def(menu: Menu, cmd: Cmd, name: T, keys: &'static [Chord]) -> Def {
    Def {
        cmd,
        name,
        menu,
        sub: None,
        sep: false,
        scope: Scope::Global,
        keys,
        hint: "",
    }
}
impl Def {
    const fn sep(self) -> Self {
        Self { sep: true, ..self }
    }
    const fn sub(self, t: T) -> Self {
        Self { sub: Some(t), ..self }
    }
    const fn ed(self) -> Self {
        Self {
            scope: Scope::Editor,
            ..self
        }
    }
    const fn hint(self, hint: &'static str) -> Self {
        Self { hint, ..self }
    }
}

use Menu::{Edit as E, File as F, Format as M, Search as S, Tools as X, View as V};
use rp_editor::Command as C;

pub static COMMANDS: &[Def] = &[
    def(F, Cmd::New, T::New, &[ctrl(Key::N)]),
    def(F, Cmd::Open, T::Open, &[ctrl(Key::O)]),
    def(F, Cmd::OpenFolder, T::OpenFolder, &[]),
    def(F, Cmd::Recent, T::RecentFiles, &[shift(ctrl(Key::O))]),
    def(F, Cmd::ReopenClosed, T::ReopenClosed, &[shift(ctrl(Key::T))]),
    def(F, Cmd::Save, T::Save, &[ctrl(Key::S)]).sep(),
    def(F, Cmd::SaveAs, T::SaveAs, &[alt(ctrl(Key::S))]),
    def(F, Cmd::SaveAll, T::SaveAll, &[shift(ctrl(Key::S))]),
    def(F, Cmd::Revert, T::Revert, &[]),
    def(F, Cmd::CopyPath, T::CopyPath, &[]).sep(),
    def(F, Cmd::Reveal, T::Reveal, &[]),
    def(F, Cmd::CloseTab, T::CloseTab, &[ctrl(Key::W)]).sep(),
    def(F, Cmd::CloseOthers, T::CloseOthers, &[]),
    def(F, Cmd::CloseAll, T::CloseAll, &[shift(ctrl(Key::W))]),
    def(F, Cmd::Exit, T::Exit, &[]).sep().hint("Alt+F4"),
    //
    def(E, Cmd::Edit(C::Undo), T::Undo, &[ctrl(Key::Z)]).ed(),
    def(
        E,
        Cmd::Edit(C::Redo),
        T::Redo,
        &[ctrl(Key::Y), shift(ctrl(Key::Z))],
    )
    .ed(),
    def(E, Cmd::Edit(C::Cut), T::Cut, &[]).ed().sep().hint("Ctrl+X"),
    def(E, Cmd::Edit(C::Copy), T::Copy, &[]).ed().hint("Ctrl+C"),
    def(E, Cmd::Paste, T::Paste, &[]).ed().hint("Ctrl+V"),
    def(E, Cmd::Edit(C::SelectAll), T::SelectAll, &[ctrl(Key::A)]).ed(),
    def(E, Cmd::Op(Op::DuplicateLines), T::DuplicateLines, &[ctrl(Key::D)])
        .ed()
        .sub(T::SubLines)
        .sep(),
    def(E, Cmd::Op(Op::DeleteLines), T::DeleteLines, &[ctrl(Key::L)])
        .ed()
        .sub(T::SubLines),
    def(
        E,
        Cmd::Op(Op::MoveLinesUp),
        T::MoveLinesUp,
        &[shift(ctrl(Key::ArrowUp))],
    )
    .ed()
    .sub(T::SubLines),
    def(
        E,
        Cmd::Op(Op::MoveLinesDown),
        T::MoveLinesDown,
        &[shift(ctrl(Key::ArrowDown))],
    )
    .ed()
    .sub(T::SubLines),
    def(E, Cmd::Op(Op::JoinLines), T::JoinLines, &[ctrl(Key::J)])
        .ed()
        .sub(T::SubLines),
    def(E, Cmd::Op(Op::SortAscending), T::SortAscending, &[])
        .ed()
        .sub(T::SubLines)
        .sep(),
    def(E, Cmd::Op(Op::SortDescending), T::SortDescending, &[])
        .ed()
        .sub(T::SubLines),
    def(E, Cmd::Op(Op::SortNatural), T::SortNatural, &[])
        .ed()
        .sub(T::SubLines),
    def(E, Cmd::Op(Op::ReverseLines), T::ReverseLines, &[])
        .ed()
        .sub(T::SubLines),
    def(E, Cmd::Op(Op::RemoveDuplicateLines), T::RemoveDuplicateLines, &[])
        .ed()
        .sub(T::SubLines)
        .sep(),
    def(E, Cmd::Op(Op::RemoveEmptyLines), T::RemoveEmptyLines, &[])
        .ed()
        .sub(T::SubLines),
    def(E, Cmd::Op(Op::Upper), T::Upper, &[shift(ctrl(Key::U))])
        .ed()
        .sub(T::SubCase),
    def(E, Cmd::Op(Op::Lower), T::Lower, &[ctrl(Key::U)])
        .ed()
        .sub(T::SubCase),
    def(E, Cmd::Op(Op::TitleCase), T::TitleCase, &[])
        .ed()
        .sub(T::SubCase),
    def(E, Cmd::Op(Op::InvertCase), T::InvertCase, &[])
        .ed()
        .sub(T::SubCase),
    def(E, Cmd::Op(Op::TrimTrailing), T::TrimTrailing, &[])
        .ed()
        .sub(T::SubBlank),
    def(E, Cmd::Op(Op::TrimLeading), T::TrimLeading, &[])
        .ed()
        .sub(T::SubBlank),
    def(E, Cmd::Op(Op::TabsToSpaces), T::TabsToSpaces, &[])
        .ed()
        .sub(T::SubBlank)
        .sep(),
    def(E, Cmd::Op(Op::SpacesToTabs), T::SpacesToTabs, &[])
        .ed()
        .sub(T::SubBlank),
    def(
        E,
        Cmd::Op(Op::ToggleLineComment),
        T::ToggleComment,
        &[ctrl(Key::Q)],
    )
    .ed(),
    def(E, Cmd::Edit(C::Indent), T::Indent, &[])
        .ed()
        .sep()
        .hint("Tab"),
    def(E, Cmd::Edit(C::Outdent), T::Outdent, &[])
        .ed()
        .hint("Shift+Tab"),
    def(
        E,
        Cmd::Edit(C::SelectNextOccurrence),
        T::SelectNextOccurrence,
        &[shift(ctrl(Key::D))],
    )
    .ed()
    .sub(T::SubCarets)
    .sep(),
    def(
        E,
        Cmd::Edit(C::AddCaretAbove),
        T::AddCaretAbove,
        &[alt(ctrl(Key::ArrowUp))],
    )
    .ed()
    .sub(T::SubCarets),
    def(
        E,
        Cmd::Edit(C::AddCaretBelow),
        T::AddCaretBelow,
        &[alt(ctrl(Key::ArrowDown))],
    )
    .ed()
    .sub(T::SubCarets),
    def(E, Cmd::Edit(C::SingleCaret), T::SingleCaret, &[])
        .ed()
        .sub(T::SubCarets),
    //
    def(S, Cmd::Find, T::Find, &[ctrl(Key::F)]),
    def(S, Cmd::Replace, T::Replace, &[ctrl(Key::H)]),
    def(S, Cmd::FindNext, T::FindNext, &[key(Key::F3)]),
    def(S, Cmd::FindPrev, T::FindPrev, &[shift(key(Key::F3))]),
    def(S, Cmd::MarkAll, T::MarkAll, &[]),
    def(S, Cmd::FindInFolder, T::FindInFolder, &[shift(ctrl(Key::F))]).sep(),
    def(S, Cmd::GoToLine, T::GoToLine, &[ctrl(Key::G)]).sep(),
    def(
        S,
        Cmd::Edit(C::MatchingBracket),
        T::MatchingBracket,
        &[ctrl(Key::B)],
    )
    .ed(),
    def(
        S,
        Cmd::Edit(C::ToggleBookmark),
        T::ToggleBookmark,
        &[ctrl(Key::F2)],
    )
    .sep(),
    def(S, Cmd::Edit(C::NextBookmark), T::NextBookmark, &[key(Key::F2)]),
    def(
        S,
        Cmd::Edit(C::PrevBookmark),
        T::PrevBookmark,
        &[shift(key(Key::F2))],
    ),
    def(S, Cmd::Edit(C::ClearBookmarks), T::ClearBookmarks, &[]),
    //
    def(V, Cmd::Palette, T::Palette, &[shift(ctrl(Key::P))]),
    def(V, Cmd::Sidebar, T::Sidebar, &[shift(ctrl(Key::E))]).sep(),
    def(V, Cmd::WordWrap, T::WordWrap, &[]),
    def(V, Cmd::Whitespace, T::Whitespace, &[]),
    def(V, Cmd::LineNumbers, T::LineNumbers, &[]),
    def(V, Cmd::Minimap, T::Minimap, &[]),
    def(
        V,
        Cmd::ZoomIn,
        T::ZoomIn,
        &[ctrl(Key::Plus), shift(ctrl(Key::Plus)), ctrl(Key::Equals)],
    )
    .sep(),
    def(V, Cmd::ZoomOut, T::ZoomOut, &[ctrl(Key::Minus)]),
    def(V, Cmd::ZoomReset, T::ZoomReset, &[ctrl(Key::Num0)]),
    def(V, Cmd::Split, T::Split, &[]).sep(),
    def(V, Cmd::MoveToOtherView, T::MoveToOtherView, &[]),
    def(V, Cmd::FocusOtherView, T::FocusOtherView, &[key(Key::F8)]),
    def(
        V,
        Cmd::NextTab,
        T::NextTab,
        &[ctrl(Key::Tab), ctrl(Key::PageDown)],
    )
    .sep(),
    def(
        V,
        Cmd::PrevTab,
        T::PrevTab,
        &[shift(ctrl(Key::Tab)), ctrl(Key::PageUp)],
    ),
    def(V, Cmd::FullScreen, T::FullScreen, &[key(Key::F11)]).sep(),
    //
    def(M, Cmd::PickLanguage, T::PickLanguage, &[]),
    def(M, Cmd::ReopenEncoding, T::ReopenEncoding, &[]).sep(),
    def(M, Cmd::ConvertEncoding, T::ConvertEncoding, &[]),
    def(M, Cmd::Eol(Eol::CrLf), T::EolCrLf, &[]).sep().sub(T::SubEol),
    def(M, Cmd::Eol(Eol::Lf), T::EolLf, &[]).sub(T::SubEol),
    def(M, Cmd::Eol(Eol::Cr), T::EolCr, &[]).sub(T::SubEol),
    def(M, Cmd::Op(Op::JsonFormat), T::JsonFormat, &[]).ed().sep(),
    def(M, Cmd::Op(Op::JsonMinify), T::JsonMinify, &[]).ed(),
    //
    def(X, Cmd::Settings, T::Settings, &[ctrl(Key::Comma)]),
    def(X, Cmd::About, T::About, &[]).sep(),
];

pub fn find(cmd: Cmd) -> Option<&'static Def> {
    COMMANDS.iter().find(|d| d.cmd == cmd)
}

/// AltGr, Ctrl+Alt olarak da bildirilebilir; metin üreten tuş kısayol değildir.
fn chord_at(events: &[Event], i: usize) -> Option<(Key, Modifiers)> {
    let Event::Key {
        key,
        pressed: true,
        modifiers: m,
        ..
    } = &events[i]
    else {
        return None;
    };
    let typing = m.alt && matches!(events.get(i + 1), Some(Event::Text(_)));
    let known = || COMMANDS.iter().flat_map(|d| d.keys).any(|c| c.matches(*key, *m));
    (!typing && known()).then_some((*key, *m))
}

/// Tek karede bir kısayoldan önce yazı geldiyse kısayolu ve sonrasını, kısayolla başlıyorsa ondan
/// sonrakileri ayırıp döndürür. Aynı kısayolun tekrarı (basılı tutma) bölünmez.
pub fn split_batch(events: &mut Vec<Event>) -> Vec<Event> {
    let is_input = |e: &Event| {
        matches!(
            e,
            Event::Key { .. }
                | Event::Text(_)
                | Event::Ime(_)
                | Event::Paste(_)
                | Event::PasteImage(_)
                | Event::Cut
                | Event::Copy
        )
    };
    let acts = |e: &Event| {
        (is_input(e) && !matches!(e, Event::Key { pressed: false, .. }))
            || matches!(e, Event::PointerButton { .. })
    };
    let mut first = None;
    let cut = (0..events.len()).find(|&i| match (&first, chord_at(events, i)) {
        (None, None) => {
            if acts(&events[i]) {
                first = Some(None);
            }
            false
        }
        (None, chord) => {
            first = Some(chord);
            false
        }
        (Some(None), chord) => chord.is_some(),
        (Some(run), chord) => acts(&events[i]) && chord != *run,
    });
    let Some(cut) = cut else { return vec![] };
    // Fare olayları egui'de zaten bu karede işlendi; yalnızca tuşlar bekler.
    let (rest, stay) = events.drain(cut..).partition(is_input);
    events.extend::<Vec<Event>>(stay);
    rest
}

/// Olaylardaki kısayolları ayıklar ve sırasıyla komutları döndürür.
pub fn take_shortcuts(events: &mut Vec<Event>, text_focused: bool) -> Vec<Cmd> {
    let mut out = Vec::new();
    let mut kept = Vec::with_capacity(events.len());
    let mut it = std::mem::take(events).into_iter().peekable();
    while let Some(e) = it.next() {
        let hit = match &e {
            Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } => {
                // AltGr, Ctrl+Alt olarak da bildirilebilir; metin üreten tuş kısayol değildir.
                let typing = m.alt && matches!(it.peek(), Some(Event::Text(_)));
                COMMANDS.iter().find(|d| {
                    !typing
                        && (d.scope == Scope::Global || !text_focused)
                        && d.keys.iter().any(|c| c.matches(*key, *m))
                })
            }
            _ => None,
        };
        match hit {
            Some(d) => out.push(d.cmd),
            None => kept.push(e),
        }
    }
    *events = kept;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn shortcuts_are_unique() {
        let all: Vec<_> = COMMANDS
            .iter()
            .flat_map(|d| d.keys.iter().map(move |k| (d.cmd, k)))
            .collect();
        for (i, (cmd, k)) in all.iter().enumerate() {
            for (other, k2) in &all[i + 1..] {
                assert_ne!(k, k2, "{cmd:?} ve {other:?} aynı kısayolu kullanıyor");
            }
        }
    }

    #[test]
    fn commands_and_names_are_unique() {
        for (i, a) in COMMANDS.iter().enumerate() {
            for b in &COMMANDS[i + 1..] {
                assert_ne!(a.cmd, b.cmd);
                for lang in [Lang::Tr, Lang::En] {
                    assert_ne!(lang.t(a.name), lang.t(b.name));
                }
            }
        }
    }

    /// Tek başına Alt+harf, AltGr ile yazılan karakterleri (@, €, ß...) yutar.
    #[test]
    fn no_alt_only_character_shortcuts() {
        for d in COMMANDS {
            for k in d.keys {
                assert!(!k.alt || k.ctrl, "{:?}", d.cmd);
                // Pano kısayolları egui tarafından olaya çevrilir.
                assert!(!(k.ctrl && !k.alt && !k.shift && matches!(k.key, Key::C | Key::X | Key::V)));
            }
        }
    }

    #[test]
    fn notepad_plus_plus_shortcuts() {
        for (cmd, text) in [
            (Cmd::New, "Ctrl+N"),
            (Cmd::Open, "Ctrl+O"),
            (Cmd::Save, "Ctrl+S"),
            (Cmd::SaveAs, "Ctrl+Alt+S"),
            (Cmd::CloseTab, "Ctrl+W"),
            (Cmd::Find, "Ctrl+F"),
            (Cmd::Replace, "Ctrl+H"),
            (Cmd::GoToLine, "Ctrl+G"),
            (Cmd::FindNext, "F3"),
            (Cmd::FindPrev, "Shift+F3"),
            (Cmd::FindInFolder, "Ctrl+Shift+F"),
            (Cmd::Op(Op::DuplicateLines), "Ctrl+D"),
            (Cmd::Op(Op::DeleteLines), "Ctrl+L"),
            (Cmd::Op(Op::MoveLinesUp), "Ctrl+Shift+↑"),
            (Cmd::Op(Op::ToggleLineComment), "Ctrl+Q"),
            (Cmd::Op(Op::Lower), "Ctrl+U"),
            (Cmd::Op(Op::Upper), "Ctrl+Shift+U"),
            (Cmd::Edit(C::ToggleBookmark), "Ctrl+F2"),
            (Cmd::Edit(C::NextBookmark), "F2"),
            (Cmd::Edit(C::MatchingBracket), "Ctrl+B"),
            (Cmd::Palette, "Ctrl+Shift+P"),
        ] {
            assert_eq!(find(cmd).unwrap().shortcut_text(), text);
        }
    }

    #[test]
    fn take_shortcuts_is_exact_and_scoped() {
        let ev = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut e = vec![
            ev(Key::S, Modifiers::COMMAND | Modifiers::SHIFT),
            ev(Key::D, Modifiers::COMMAND),
            ev(Key::S, Modifiers::ALT),
        ];
        assert_eq!(take_shortcuts(&mut e.clone(), true), [Cmd::SaveAll]);
        assert_eq!(
            take_shortcuts(&mut e, false),
            [Cmd::SaveAll, Cmd::Op(Op::DuplicateLines)]
        );
        assert_eq!(e.len(), 1);
    }

    #[test]
    fn menu_letters_are_unique_and_visible() {
        for lang in [Lang::Tr, Lang::En] {
            let mut seen = vec![];
            for (_, title, letter) in Menu::ALL {
                let c = lang.t(letter);
                assert!(Key::from_name(c).is_some());
                assert!(lang.t(title).to_uppercase().contains(c), "{c}");
                assert!(!seen.contains(&c));
                seen.push(c);
            }
        }
    }

    #[test]
    fn batches_split_around_shortcuts() {
        let ev = |key, modifiers, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let text = |s: &str| Event::Text(s.into());
        let (n, z) = (
            ev(Key::N, Modifiers::COMMAND, true),
            ev(Key::Z, Modifiers::COMMAND, true),
        );
        let up = ev(Key::A, Modifiers::NONE, false);
        let mut all = vec![up.clone(), text("a"), up.clone(), n.clone(), text("b"), z.clone()];
        let mut frames = vec![];
        while !all.is_empty() {
            let rest = split_batch(&mut all);
            frames.push(std::mem::replace(&mut all, rest));
        }
        assert_eq!(
            frames,
            [
                vec![up.clone(), text("a"), up.clone()],
                vec![n],
                vec![text("b")],
                vec![z.clone()]
            ]
        );
        // Basılı tutulan kısayol ve AltGr ile yazılan karakter bölünmez.
        let altgr = ev(Key::Q, Modifiers::COMMAND | Modifiers::ALT, true);
        for mut one in [vec![z.clone(), up.clone(), z], vec![text("a"), altgr, text("@")]] {
            assert_eq!(split_batch(&mut one), []);
        }
    }

    #[test]
    fn altgr_typing_is_not_a_shortcut() {
        let ev = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let altgr = Modifiers::COMMAND | Modifiers::ALT;
        let mut e = vec![
            ev(Key::Q, altgr),
            Event::Text("@".into()),
            ev(Key::S, altgr),
            Event::Text("ß".into()),
            ev(Key::Q, Modifiers::ALT),
        ];
        assert_eq!(take_shortcuts(&mut e, false), []);
        assert_eq!(e.len(), 5);
        assert_eq!(take_shortcuts(&mut vec![ev(Key::S, altgr)], false), [Cmd::SaveAs]);
    }
}
