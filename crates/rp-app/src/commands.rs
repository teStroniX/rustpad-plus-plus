//! Merkezi komut kaydı: menüler, kısayollar ve palet buradan beslenir.
use crate::i18n::T;
use egui::{Event, Key, Modifiers};
use rp_ops::Op;
use rp_text::Eol;
use std::cell::RefCell;
use std::collections::BTreeMap;

const MAC: bool = cfg!(target_os = "macos");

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
    /// Etkin dosyayı kolay erişime ekler.
    AddQuick,
    Encrypt,
    Decrypt,
    Exit,
    /// `rp-editor` komutu.
    Edit(rp_editor::Command),
    Paste,
    Op(Op),
    /// Seçili belirtecin içeriğini yeni sekmede açar.
    ReadJwt,
    /// İstek dosyası açar.
    NewHttp,
    HttpRunAll,
    Find,
    Replace,
    FindNext,
    FindPrev,
    MarkAll,
    /// Yalnızca aranan metni içeren satırları gösterir.
    FilterLines,
    /// Makro kaydını başlatır ya da bitirir.
    MacroRecord,
    MacroPlay,
    MacroRepeat,
    /// Yazılan sözcük için öneri listesi.
    Complete,
    /// Dilin kod parçacıklarından seçtirir.
    Snippets,
    EditSnippets,
    /// Dosyanın sonuna eklenenleri canlı gösterir.
    Follow,
    FindInFolder,
    ReplaceInFolder,
    /// Klasör aramasının sonraki sonucu.
    NextResult,
    PrevResult,
    GoToFile,
    GoToSymbol,
    Outline,
    /// İmleçteki Git değişikliği.
    ShowChange,
    RevertChange,
    CompareCommit,
    /// Kenar panelinde Git.
    GitPanel,
    GitPull,
    GitPush,
    GitFetch,
    GitBranch,
    /// Dalın commit'leri.
    GitHistory,
    /// Etkin dosyanın eski halleri.
    FileHistory,
    /// İmleçteki satırı değiştiren commit.
    LineCommit,
    /// Satırın sahibini satırın sonunda gösterir.
    Blame,
    GoToLine,
    /// Markdown önizlemesini açıp kapatır.
    Preview,
    /// Önizlemeyi editörün yanında gösterir.
    PreviewSide,
    /// Dosyanın diskteki adını değiştirir.
    Rename,
    Palette,
    Toolbar,
    Sidebar,
    QuickAccess,
    /// Kenar panelinde açık sekmeler.
    OpenTabs,
    WordWrap,
    Whitespace,
    IndentGuides,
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
    /// Açık dosyayı diline göre çalıştırır.
    Run,
    RunCommands,
    /// Terminal panelini açar, odaklar veya gizler.
    Terminal,
    NewTerminal,
    TerminalWindow,
    PickTerminal,
    Compare,
    NextDiff,
    PrevDiff,
    /// Farkı veya hepsini karşı tarafa aktarır.
    CopyDiff {
        right: bool,
        all: bool,
    },
    ReopenEncoding,
    ConvertEncoding,
    Eol(Eol),
    Theme,
    Settings,
    About,
    Updates,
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
        // ⌘Tab macOS'ta uygulama değiştirir; sekmeler orada da Ctrl+Tab ile gezilir.
        let ctrl = m.command || (MAC && k == Key::Tab && m.ctrl);
        self.key == k && self.ctrl == ctrl && self.shift == m.shift && self.alt == m.alt
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        let names = if MAC {
            let ctrl = if self.key == Key::Tab { "⌃" } else { "" };
            let command = if self.key == Key::Tab { "" } else { "⌘" };
            [
                (self.ctrl, ctrl),
                (self.alt, "⌥"),
                (self.shift, "⇧"),
                (self.ctrl, command),
            ]
        } else {
            [
                (self.ctrl, "Ctrl+"),
                (self.alt, "Alt+"),
                (self.shift, "Shift+"),
                (false, ""),
            ]
        };
        for (on, name) in names {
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
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::Slash => "/",
            k => k.name(),
        });
        s
    }
    /// Ayar dosyasındaki yazımı.
    pub fn id(&self) -> String {
        let shown = [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        let mods: String = shown.iter().filter(|m| m.0).map(|m| m.1).collect();
        mods + self.key.name()
    }
    /// Tanınmayan ya da kısayol olamayacak yazım `None` verir.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+').map(str::trim).rev();
        let mut c = key(Key::from_name(parts.next()?)?);
        for m in parts {
            let on = match m.to_ascii_lowercase().as_str() {
                "ctrl" => &mut c.ctrl,
                "alt" => &mut c.alt,
                "shift" => &mut c.shift,
                _ => return None,
            };
            *on = true;
        }
        c.problem().is_none().then_some(c)
    }
    /// Kısayol olamamasının nedeni.
    pub fn problem(&self) -> Option<T> {
        let function = Key::ALL
            .iter()
            .position(|k| *k == Key::F1)
            .zip(Key::ALL.iter().position(|k| *k == self.key));
        let function = function.is_some_and(|(first, k)| (first..first + 24).contains(&k));
        match self.key {
            Key::C | Key::X | Key::V if self.ctrl => Some(T::KeyClipboard),
            // macOS'ta ⌥Esc karakter yazmaz; Windows'ta Alt+Esc pencere değiştirir.
            Key::Escape if MAC && self.alt && !self.ctrl => None,
            _ if self.alt && !self.ctrl => Some(T::KeyAltMenus),
            _ if !self.ctrl && !function => Some(T::KeyNeedsCtrl),
            _ => None,
        }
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
        self.chords()
            .first()
            .map_or_else(|| hint_text(self.hint), Chord::text)
    }
    /// Kullanıcının değişiklikleriyle geçerli kısayollar.
    pub fn chords(&self) -> Vec<Chord> {
        KEYMAP.with_borrow(|m| {
            let at = COMMANDS.iter().position(|d| d.cmd == self.cmd);
            at.map_or_else(Vec::new, |i| m.keys[i].clone())
        })
    }
    /// Ayar dosyasındaki adı.
    pub fn id(&self) -> String {
        format!("{:?}", self.name)
    }
}

/// Sistemin ya da egui'nin işlediği tuşun gösterimi.
fn hint_text(hint: &str) -> String {
    match hint {
        "Alt+F4" if MAC => "⌘Q".into(),
        _ if MAC => hint.replace("Ctrl+", "⌘").replace("Shift+", "⇧"),
        _ => hint.to_owned(),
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
    /// macOS'un kendi kısayollarıyla çakışmayan tuşlar.
    const fn mac(self, keys: &'static [Chord]) -> Self {
        if MAC { Self { keys, ..self } } else { self }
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
    def(F, Cmd::Rename, T::RenameFile, &[]).sep(),
    def(F, Cmd::CopyPath, T::CopyPath, &[]),
    def(F, Cmd::Reveal, T::Reveal, &[]),
    def(F, Cmd::AddQuick, T::AddQuick, &[]),
    def(F, Cmd::Encrypt, T::Encrypt, &[]).sep(),
    def(F, Cmd::Decrypt, T::Decrypt, &[]),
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
    .mac(&[shift(ctrl(Key::Z)), ctrl(Key::Y)])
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
    .mac(&[alt(shift(ctrl(Key::ArrowUp)))])
    .ed()
    .sub(T::SubLines),
    def(
        E,
        Cmd::Op(Op::MoveLinesDown),
        T::MoveLinesDown,
        &[shift(ctrl(Key::ArrowDown))],
    )
    .mac(&[alt(shift(ctrl(Key::ArrowDown)))])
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
    def(E, Cmd::Op(Op::Base64Encode), T::Base64Encode, &[])
        .ed()
        .sub(T::SubEncode),
    def(E, Cmd::Op(Op::Base64Decode), T::Base64Decode, &[])
        .ed()
        .sub(T::SubEncode),
    def(E, Cmd::Op(Op::UrlEncode), T::UrlEncode, &[])
        .ed()
        .sub(T::SubEncode)
        .sep(),
    def(E, Cmd::Op(Op::UrlDecode), T::UrlDecode, &[])
        .ed()
        .sub(T::SubEncode),
    def(E, Cmd::Op(Op::TimeToDate), T::TimeToDate, &[])
        .ed()
        .sub(T::SubEncode)
        .sep(),
    def(E, Cmd::Op(Op::DateToTime), T::DateToTime, &[])
        .ed()
        .sub(T::SubEncode),
    def(E, Cmd::ReadJwt, T::ReadJwt, &[]).sub(T::SubEncode).sep(),
    def(E, Cmd::Op(Op::Sha256), T::Sha256, &[]).ed().sub(T::SubEncode),
    def(E, Cmd::Op(Op::NewGuid), T::NewGuid, &[])
        .ed()
        .sub(T::SubEncode)
        .sep(),
    def(
        E,
        Cmd::Op(Op::ToggleLineComment),
        T::ToggleComment,
        &[ctrl(Key::Q)],
    )
    .mac(&[ctrl(Key::Slash)])
    .ed(),
    def(E, Cmd::Complete, T::CompleteWord, &[ctrl(Key::Space)])
        .mac(&[alt(key(Key::Escape))])
        .ed(),
    def(E, Cmd::Snippets, T::InsertSnippet, &[]),
    def(E, Cmd::EditSnippets, T::SnippetEdit, &[]),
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
    def(S, Cmd::Replace, T::Replace, &[ctrl(Key::H)]).mac(&[alt(ctrl(Key::F))]),
    def(S, Cmd::FindNext, T::FindNext, &[key(Key::F3)]).mac(&[ctrl(Key::G), key(Key::F3)]),
    def(S, Cmd::FindPrev, T::FindPrev, &[shift(key(Key::F3))])
        .mac(&[shift(ctrl(Key::G)), shift(key(Key::F3))]),
    def(S, Cmd::MarkAll, T::MarkAll, &[]),
    def(S, Cmd::FilterLines, T::FilterLines, &[shift(ctrl(Key::L))]),
    def(S, Cmd::FindInFolder, T::FindInFolder, &[shift(ctrl(Key::F))]).sep(),
    def(
        S,
        Cmd::ReplaceInFolder,
        T::ReplaceInFolder,
        &[shift(ctrl(Key::H))],
    ),
    def(S, Cmd::NextResult, T::NextResult, &[key(Key::F4)]),
    def(S, Cmd::PrevResult, T::PrevResult, &[shift(key(Key::F4))]),
    def(S, Cmd::GoToFile, T::GoToFile, &[ctrl(Key::P)]).sep(),
    def(S, Cmd::GoToSymbol, T::GoToSymbol, &[alt(ctrl(Key::O))]),
    def(S, Cmd::GoToLine, T::GoToLine, &[ctrl(Key::G)]).mac(&[alt(ctrl(Key::G))]),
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
    def(V, Cmd::Follow, T::Follow, &[]),
    def(V, Cmd::Toolbar, T::Toolbar, &[]).sep(),
    def(V, Cmd::Sidebar, T::Sidebar, &[shift(ctrl(Key::E))]),
    def(V, Cmd::QuickAccess, T::QuickAccess, &[shift(ctrl(Key::K))]),
    def(V, Cmd::OpenTabs, T::OpenTabs, &[shift(ctrl(Key::B))]),
    def(V, Cmd::Outline, T::Outline, &[]),
    def(V, Cmd::WordWrap, T::WordWrap, &[]),
    def(V, Cmd::Whitespace, T::Whitespace, &[]),
    def(V, Cmd::IndentGuides, T::IndentGuides, &[]),
    def(V, Cmd::Edit(C::ToggleFold), T::ToggleFold, &[ctrl(Key::M)])
        .mac(&[alt(ctrl(Key::M))])
        .ed()
        .sub(T::SubFold),
    def(V, Cmd::Edit(C::FoldAll), T::FoldAll, &[]).sub(T::SubFold),
    def(V, Cmd::Edit(C::UnfoldAll), T::UnfoldAll, &[]).sub(T::SubFold),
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
    def(V, Cmd::Theme, T::PickTheme, &[]).sep(),
    def(V, Cmd::Preview, T::MdPreview, &[shift(ctrl(Key::M))]).sep(),
    def(V, Cmd::PreviewSide, T::PreviewSide, &[]),
    def(V, Cmd::Split, T::Split, &[]).sep(),
    def(V, Cmd::MoveToOtherView, T::MoveToOtherView, &[]),
    def(V, Cmd::FocusOtherView, T::FocusOtherView, &[key(Key::F8)]),
    def(
        V,
        Cmd::NextTab,
        T::NextTab,
        &[ctrl(Key::Tab), ctrl(Key::PageDown)],
    )
    .mac(&[ctrl(Key::Tab), alt(ctrl(Key::ArrowRight))])
    .sep(),
    def(
        V,
        Cmd::PrevTab,
        T::PrevTab,
        &[shift(ctrl(Key::Tab)), ctrl(Key::PageUp)],
    )
    .mac(&[shift(ctrl(Key::Tab)), alt(ctrl(Key::ArrowLeft))]),
    def(V, Cmd::FullScreen, T::FullScreen, &[key(Key::F11)])
        .mac(&[shift(ctrl(Key::Enter)), key(Key::F11)])
        .sep(),
    //
    def(M, Cmd::PickLanguage, T::PickLanguage, &[]),
    def(M, Cmd::ReopenEncoding, T::ReopenEncoding, &[]).sep(),
    def(M, Cmd::ConvertEncoding, T::ConvertEncoding, &[]),
    def(M, Cmd::Eol(Eol::CrLf), T::EolCrLf, &[]).sep().sub(T::SubEol),
    def(M, Cmd::Eol(Eol::Lf), T::EolLf, &[]).sub(T::SubEol),
    def(M, Cmd::Eol(Eol::Cr), T::EolCr, &[]).sub(T::SubEol),
    def(M, Cmd::Op(Op::Format), T::Format, &[]).ed().sep(),
    def(M, Cmd::Op(Op::Minify), T::Minify, &[]).ed(),
    //
    def(X, Cmd::Run, T::Run, &[key(Key::F5)]),
    def(X, Cmd::RunCommands, T::RunCommands, &[]),
    def(X, Cmd::NewHttp, T::HttpNew, &[]).sub(T::SubHttp),
    def(X, Cmd::HttpRunAll, T::HttpRunAll, &[]).sub(T::SubHttp),
    def(X, Cmd::Terminal, T::OpenTerminal, &[shift(key(Key::F5))]).sep(),
    def(X, Cmd::NewTerminal, T::NewTerminal, &[shift(ctrl(Key::F5))]),
    def(X, Cmd::TerminalWindow, T::TerminalWindow, &[]),
    def(X, Cmd::PickTerminal, T::PickTerminal, &[]),
    def(X, Cmd::MacroRecord, T::MacroRecord, &[shift(ctrl(Key::R))])
        .sep()
        .sub(T::SubMacro),
    def(X, Cmd::MacroPlay, T::MacroPlay, &[ctrl(Key::R)]).sub(T::SubMacro),
    def(X, Cmd::MacroRepeat, T::MacroRepeat, &[]).sub(T::SubMacro),
    def(X, Cmd::Compare, T::Compare, &[ctrl(Key::F7)]).sep(),
    def(X, Cmd::NextDiff, T::NextDiff, &[key(Key::F7)]),
    def(X, Cmd::PrevDiff, T::PrevDiff, &[shift(key(Key::F7))]),
    def(X, Cmd::GitPanel, T::GitPanel, &[shift(ctrl(Key::G))])
        .mac(&[])
        .sep()
        .sub(T::SubGit),
    def(X, Cmd::GitPull, T::GitPull, &[]).sub(T::SubGit),
    def(X, Cmd::GitPush, T::GitPush, &[]).sub(T::SubGit),
    def(X, Cmd::GitFetch, T::GitFetch, &[]).sub(T::SubGit),
    def(X, Cmd::GitBranch, T::GitBranch, &[]).sub(T::SubGit),
    def(X, Cmd::GitHistory, T::GitHistory, &[]).sub(T::SubGit).sep(),
    def(X, Cmd::FileHistory, T::FileHistory, &[]).sub(T::SubGit),
    def(X, Cmd::LineCommit, T::LineCommit, &[]).sub(T::SubGit),
    def(X, Cmd::Blame, T::GitBlame, &[]).sub(T::SubGit),
    def(X, Cmd::CompareCommit, T::CompareCommit, &[shift(ctrl(Key::F7))]),
    def(X, Cmd::ShowChange, T::ShowChange, &[]),
    def(X, Cmd::RevertChange, T::RevertChange, &[alt(ctrl(Key::Z))]),
    def(X, COPY_RIGHT, T::CopyDiffRight, &[key(Key::F9)]).sep(),
    def(X, COPY_LEFT, T::CopyDiffLeft, &[shift(key(Key::F9))]),
    def(
        X,
        Cmd::CopyDiff {
            right: true,
            all: true,
        },
        T::CopyAllRight,
        &[],
    ),
    def(
        X,
        Cmd::CopyDiff {
            right: false,
            all: true,
        },
        T::CopyAllLeft,
        &[],
    ),
    def(X, Cmd::Settings, T::Settings, &[ctrl(Key::Comma)]).sep(),
    def(X, Cmd::Updates, T::CheckUpdates, &[]).sep(),
    def(X, Cmd::About, T::About, &[]),
];

pub const COPY_RIGHT: Cmd = Cmd::CopyDiff {
    right: true,
    all: false,
};
pub const COPY_LEFT: Cmd = Cmd::CopyDiff {
    right: false,
    all: false,
};

pub fn find(cmd: Cmd) -> Option<&'static Def> {
    COMMANDS.iter().find(|d| d.cmd == cmd)
}

/// Komut adına göre değiştirilmiş kısayollar; boş liste kısayolu kaldırır.
pub type Overrides = BTreeMap<String, Vec<String>>;

/// Varsayılanlar ile kullanıcının değişikliklerinin birleşimi.
struct Keymap {
    /// `COMMANDS` sırasıyla.
    keys: Vec<Vec<Chord>>,
    /// Kimsede kalmayan varsayılanlar; editörün aynı tuştaki yerleşik işi de çalışmaz.
    dead: Vec<Chord>,
}

impl Keymap {
    fn new(changes: &Overrides) -> Self {
        let own = |d: &Def| {
            let list = changes.get(&d.id())?;
            Some(list.iter().filter_map(|t| Chord::parse(t)).collect::<Vec<_>>())
        };
        let mut keys: Vec<_> = COMMANDS.iter().map(own).collect();
        // Kullanıcının verdiği tuş, onu varsayılan olarak kullanan komuttan alınır.
        let taken: Vec<Chord> = keys.iter().flatten().flatten().copied().collect();
        for (d, k) in COMMANDS.iter().zip(&mut keys) {
            k.get_or_insert_with(|| d.keys.iter().filter(|c| !taken.contains(c)).copied().collect());
        }
        let keys: Vec<Vec<Chord>> = keys.into_iter().flatten().collect();
        let defaults = COMMANDS.iter().flat_map(|d| d.keys);
        let dead = defaults
            .filter(|c| !keys.iter().flatten().any(|k| k == *c))
            .copied();
        Self {
            dead: dead.collect(),
            keys,
        }
    }
    fn find(&self, k: Key, m: Modifiers) -> impl Iterator<Item = &'static Def> {
        let hit = move |c: &Chord| c.matches(k, m);
        COMMANDS
            .iter()
            .zip(&self.keys)
            .filter(move |(_, keys)| keys.iter().any(hit))
            .map(|(d, _)| d)
    }
}

thread_local! {
    /// Tuşlar, menüler ve ipuçları aynı eşlemeyi arayüz iş parçacığında okur.
    static KEYMAP: RefCell<Keymap> = RefCell::new(Keymap::new(&Overrides::new()));
}

pub fn set_shortcuts(changes: &Overrides) {
    KEYMAP.set(Keymap::new(changes));
}

/// Tuşu şu an kullanan komut.
pub fn owner(c: Chord) -> Option<&'static Def> {
    COMMANDS.iter().find(|d| d.chords().contains(&c))
}

/// Komutun kısayollarını değiştirir. Tuşlar başka komuttaysa oradan alınır; varsayılana dönen
/// komut listeden çıkar.
pub fn assign(changes: &mut Overrides, def: &Def, chords: &[Chord]) {
    let ids = |list: &[Chord]| list.iter().map(Chord::id).collect::<Vec<_>>();
    let mut set = |d: &Def, list: &[Chord]| {
        if list == d.keys {
            changes.remove(&d.id());
        } else {
            changes.insert(d.id(), ids(list));
        }
    };
    for d in COMMANDS.iter().filter(|d| d.cmd != def.cmd) {
        let old = d.chords();
        let left: Vec<_> = old.iter().filter(|c| !chords.contains(c)).copied().collect();
        if left.len() < old.len() {
            set(d, &left);
        }
    }
    set(def, chords);
    set_shortcuts(changes);
}

/// AltGr, Ctrl+Alt olarak da bildirilebilir; metin üreten tuş kısayol değildir.
pub fn chord_at(events: &[Event], i: usize) -> Option<(Key, Modifiers)> {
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
    let known = || KEYMAP.with_borrow(|map| map.find(*key, *m).next().is_some());
    (!typing && known()).then_some((*key, *m))
}

/// Olaylardaki kısayolları ayıklar ve sırasıyla komutları döndürür.
pub fn take_shortcuts(events: &mut Vec<Event>, text_focused: bool) -> Vec<Cmd> {
    take(events, text_focused, |_| true)
}

/// Terminal odaktayken Ctrl+R, Ctrl+W gibi tuşlar kabuğundur; yalnızca pencereye ait komutlar
/// alınır.
pub fn take_shell_shortcuts(events: &mut Vec<Event>) -> Vec<Cmd> {
    take(events, true, |c| {
        matches!(
            c,
            Cmd::Terminal
                | Cmd::Run
                | Cmd::NewTerminal
                | Cmd::TerminalWindow
                | Cmd::PickTerminal
                | Cmd::Palette
                | Cmd::Settings
                | Cmd::FullScreen
                | Cmd::NextTab
                | Cmd::PrevTab
                | Cmd::ZoomIn
                | Cmd::ZoomOut
                | Cmd::ZoomReset
        )
    })
}

fn take(events: &mut Vec<Event>, text_focused: bool, allowed: impl Fn(Cmd) -> bool) -> Vec<Cmd> {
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
                let (hit, dead) = KEYMAP.with_borrow(|map| {
                    let free = |d: &&Def| (d.scope == Scope::Global || !text_focused) && allowed(d.cmd);
                    let dead = map.dead.iter().any(|c| c.matches(*key, *m));
                    (map.find(*key, *m).find(free), dead && !text_focused)
                });
                if dead && !typing {
                    continue;
                }
                hit.filter(|_| !typing)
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
    fn shortcuts_can_be_changed() {
        let press = |c: &str| {
            let c = Chord::parse(c).unwrap();
            let mut m = Modifiers::NONE;
            (m.ctrl, m.command, m.shift, m.alt) = (c.ctrl, c.ctrl, c.shift, c.alt);
            let mut e = vec![Event::Key {
                key: c.key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: m,
            }];
            (take_shortcuts(&mut e, false), e.len())
        };
        let def = |c| find(c).unwrap();
        let mut o = Overrides::new();
        // Başkasındaki tuş ondan alınır; geri verilince iki komut da varsayılana döner.
        let save = Chord::parse("Ctrl+S").unwrap();
        assign(&mut o, def(Cmd::Compare), &[save]);
        assert_eq!(press("Ctrl+S"), (vec![Cmd::Compare], 0));
        assert_eq!(def(Cmd::Save).shortcut_text(), "");
        assert_eq!(owner(save).unwrap().cmd, Cmd::Compare);
        assign(&mut o, def(Cmd::Save), &[save]);
        assign(&mut o, def(Cmd::Compare), def(Cmd::Compare).keys);
        assert!(o.is_empty(), "{o:?}");
        // Kaldırılan kısayol editörün yerleşik tuşuna da gitmez.
        let undo = Cmd::Edit(rp_editor::Command::Undo);
        assign(&mut o, def(undo), &[]);
        assert_eq!(press("Ctrl+Z"), (vec![], 0));
        // Elle yazılmış ayar: geçersizler atlanır, çakışan varsayılan bırakılır.
        o = [
            ("SaveAll", vec!["ctrl + shift + F9", "Alt+Q", "Q", "Ctrl+Yok"]),
            ("Yok", vec!["Ctrl+S"]),
            ("About", vec!["Ctrl+N"]),
        ]
        .map(|(k, v)| (k.to_owned(), v.into_iter().map(str::to_owned).collect()))
        .into();
        set_shortcuts(&o);
        assert_eq!(press("Ctrl+Shift+F9").0, [Cmd::SaveAll]);
        assert_eq!(press("Ctrl+S").0, [Cmd::Save]);
        assert_eq!(press("Ctrl+N").0, [Cmd::About]);
        assert_eq!(press("Ctrl+Shift+S"), (vec![], 0));
    }

    #[test]
    fn chords_round_trip_and_defaults_are_allowed() {
        for d in COMMANDS {
            for k in d.keys {
                assert_eq!(Chord::parse(&k.id()), Some(*k), "{}", k.id());
            }
        }
        for k in Key::ALL {
            let c = ctrl(*k);
            assert_eq!(Chord::parse(&c.id()).is_none(), c.problem().is_some(), "{k:?}");
        }
        for (c, bad) in [
            ("F1", false),
            ("Shift+F24", false),
            ("Alt+F1", true),
            ("Shift+A", true),
            ("Ctrl+V", true),
            ("Ctrl+Alt+K", false),
            ("Alt+Escape", !MAC),
        ] {
            assert_eq!(Chord::parse(c).is_none(), bad, "{c}");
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
                let types = !(MAC && k.key == Key::Escape);
                assert!(!k.alt || k.ctrl || !types, "{:?}", d.cmd);
                // Pano kısayolları egui tarafından olaya çevrilir.
                assert!(!(k.ctrl && !k.alt && !k.shift && matches!(k.key, Key::C | Key::X | Key::V)));
            }
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn mac_shortcuts() {
        for (cmd, text) in [
            (Cmd::Save, "⌘S"),
            (Cmd::SaveAs, "⌥⌘S"),
            (Cmd::Edit(C::Redo), "⇧⌘Z"),
            (Cmd::Edit(C::Copy), "⌘C"),
            (Cmd::Replace, "⌥⌘F"),
            (Cmd::NextTab, "⌃Tab"),
            (Cmd::Op(Op::MoveLinesUp), "⌥⇧⌘↑"),
            (Cmd::Op(Op::ToggleLineComment), "⌘/"),
            (Cmd::Exit, "⌘Q"),
        ] {
            assert_eq!(find(cmd).unwrap().shortcut_text(), text);
        }
        // Gizleme, çıkış ve küçültme sisteme kalır.
        let taken = [ctrl(Key::Q), ctrl(Key::H), alt(ctrl(Key::H)), ctrl(Key::M)];
        assert!(taken.iter().all(|c| owner(*c).is_none()));
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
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
            (Cmd::Run, "F5"),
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
