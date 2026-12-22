//! Büyük dosyalar için sanallaştırılmış egui editör bileşeni.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
mod brackets;
mod caches;
mod columns;
mod commands;
mod geo;
mod input;
mod layout;
mod mapping;
mod metrics;
mod minimap;
mod mouse;
mod nav;
mod paint;
mod scroll;
mod scrollbar;
mod selection;
mod state;
mod unit;
mod widget;

#[cfg(test)]
mod ui_tests;

use egui::Color32;
use rp_syntax::{Highlighter, TokenKind};
use rp_text::{Buffer, Edit, EditError, Eol, Selection};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct EditorTheme {
    pub background: Color32,
    pub foreground: Color32,
    pub gutter_background: Color32,
    pub gutter_foreground: Color32,
    pub gutter_active: Color32,
    pub current_line: Color32,
    pub selection: Color32,
    pub caret: Color32,
    pub match_background: Color32,
    pub match_active: Color32,
    pub bracket: Color32,
    pub whitespace: Color32,
    pub bookmark: Color32,
    pub token: fn(TokenKind) -> Color32,
}

#[derive(Clone, Debug)]
pub struct EditorOptions {
    pub font: egui::FontId,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub line_numbers: bool,
    pub minimap: bool,
    pub read_only: bool,
    pub eol: Eol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Undo,
    Redo,
    Cut,
    Copy,
    SelectAll,
    Indent,
    Outdent,
    AddCaretAbove,
    AddCaretBelow,
    /// Seçimin sonraki eşini ek imleç olarak seçer.
    SelectNextOccurrence,
    SingleCaret,
    MatchingBracket,
    ToggleBookmark,
    NextBookmark,
    PrevBookmark,
    ClearBookmarks,
}

#[derive(Clone, Debug, Default)]
pub struct EditorResponse {
    pub changed: bool,
    pub focused: bool,
    /// Ctrl+tekerlek; +1 / -1 adım.
    pub zoom_steps: i32,
    /// Metin alanının egui yanıtı (ör. sağ tık menüsü için).
    pub response: Option<egui::Response>,
}

/// Bir belgenin bir görünümü. Bölünmüş görünümde aynı buffer'ı iki görünüm paylaşır.
#[derive(Clone, Debug)]
pub struct EditorView {
    selections: Vec<Selection>,
    primary: usize,
    /// Vurgulanacak arama eşleşmeleri; sıralı.
    pub matches: Vec<Range<usize>>,
    pub active_match: Option<usize>,
    /// Sıralı bayt konumları (satır başları).
    bookmarks: Vec<usize>,
    state: state::State,
    caches: caches::Caches,
}

impl Default for EditorView {
    fn default() -> Self {
        Self {
            selections: vec![Selection::default()],
            primary: 0,
            matches: vec![],
            active_match: None,
            bookmarks: vec![],
            state: Default::default(),
            caches: Default::default(),
        }
    }
}

impl EditorView {
    /// En az bir öğe; konuma göre sıralı, çakışmasız. Son eklenen birincildir.
    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }
    pub fn primary(&self) -> Selection {
        self.selections[self.primary]
    }
    /// Seçimi ayarlar ve görünür yapar. Listedeki son öğe birincil olur.
    pub fn set_selections(&mut self, selections: Vec<Selection>) {
        if !selections.is_empty() {
            let last = selections.len() - 1;
            self.place(selections, vec![], last);
            self.state.checked = None;
            self.state.pending_line = None;
            self.state.reveal = Some(state::Reveal::Nearest);
        }
    }
    /// 0 tabanlı satıra gider, ortalar. Satır henüz indekslenmediyse indekslenince gidilir.
    pub fn go_to_line(&mut self, buffer: &Buffer, line: usize) {
        let s = buffer.snapshot();
        match s.line_start(line) {
            Some(p) => {
                self.set_selections(vec![Selection::caret(p)]);
                self.state.reveal = Some(state::Reveal::Center);
            }
            None if s.index_ready() => self.go_to_line(buffer, s.line_count().max(1) - 1),
            None => self.state.pending_line = Some(line),
        }
    }
    /// Tüm düzenlemelerin geçtiği tek yol: buffer, renklendirici ve seçimleri birlikte günceller.
    pub fn apply(
        &mut self,
        buffer: &mut Buffer,
        hl: &mut Highlighter,
        edits: &[Edit],
        after: Vec<Selection>,
        coalesce: bool,
    ) -> Result<(), EditError> {
        self.apply_impl(buffer, hl, edits, after, coalesce)
    }
    /// Aynı buffer'ı başka görünüm değiştirdiğinde seçim, yer imi ve kaydırmayı kaydırır.
    pub fn rebase(&mut self, edits: &[Edit]) {
        self.shift(edits, true);
        self.state.rebased = true;
    }
    /// Yapıştırma: imleç sayısı kadar satır varsa imleçlere dağıtılır.
    pub fn paste(&mut self, buffer: &mut Buffer, hl: &mut Highlighter, text: &str) -> Result<(), EditError> {
        self.paste_impl(buffer, hl, text)
    }
    /// Cut/Copy panoya `ctx.copy_text` ile yazar. Buffer değiştiyse `true`.
    pub fn exec(
        &mut self,
        ctx: &egui::Context,
        cmd: Command,
        b: &mut Buffer,
        hl: &mut Highlighter,
        o: &EditorOptions,
    ) -> bool {
        self.exec_impl(ctx, cmd, b, hl, o)
    }
    /// 1 tabanlı değil, 0 tabanlı (satır, görsel sütun).
    pub fn caret_position(&self, buffer: &Buffer, tab_width: usize) -> (usize, usize) {
        let s = buffer.snapshot();
        let head = self.primary().head.min(s.len());
        let (line, r) = nav::line_at(&s, head);
        (line, self.column(&s, &r, head, tab_width) as usize)
    }
    /// Kalan tüm alanı kaplar.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        buffer: &mut Buffer,
        hl: &mut Highlighter,
        theme: &EditorTheme,
        o: &EditorOptions,
    ) -> EditorResponse {
        self.show(ui, buffer, hl, theme, o)
    }

    // --- Sözleşmeye eklenenler ---

    /// Sonraki karede klavye odağını alır.
    pub fn request_focus(&mut self) {
        self.state.want_focus = true;
    }
    /// Yer imlerinin sıralı bayt konumları (oturum kaydı için).
    pub fn bookmarks(&self) -> &[usize] {
        &self.bookmarks
    }
    pub fn set_bookmarks(&mut self, mut marks: Vec<usize>) {
        marks.sort_unstable();
        marks.dedup();
        self.bookmarks = marks;
    }
    /// Insert tuşuyla açılan üzerine yazma kipi.
    pub fn overwrite(&self) -> bool {
        self.state.overwrite
    }
    /// Açıkken bu görünümün yaptığı düzenlemeler biriktirilir; diğer görünümü `rebase` etmek için.
    pub fn track_edits(&mut self, on: bool) {
        self.state.log = on.then(|| self.state.log.take().unwrap_or_default());
    }
    /// Biriken düzenleme adımları, sırayla. Her biri diğer görünümde ayrı `rebase` çağrısı ister.
    pub fn take_edits(&mut self) -> Vec<Vec<Edit>> {
        self.state.log.as_mut().map(std::mem::take).unwrap_or_default()
    }
}
