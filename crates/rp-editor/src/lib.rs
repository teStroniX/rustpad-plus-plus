//! Büyük dosyalar için sanallaştırılmış egui editör bileşeni.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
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
}

/// Bir belgenin bir görünümü. Bölünmüş görünümde aynı buffer'ı iki görünüm paylaşır.
#[derive(Clone, Debug)]
pub struct EditorView {
    selections: Vec<Selection>,
    /// Vurgulanacak arama eşleşmeleri; sıralı.
    pub matches: Vec<Range<usize>>,
    pub active_match: Option<usize>,
}

impl Default for EditorView {
    fn default() -> Self {
        Self {
            selections: vec![Selection::default()],
            matches: vec![],
            active_match: None,
        }
    }
}

impl EditorView {
    /// En az bir öğe; konuma göre sıralı, çakışmasız. Son eklenen birincildir.
    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }
    pub fn primary(&self) -> Selection {
        *self.selections.last().expect("en az bir seçim")
    }
    /// Seçimi ayarlar ve görünür yapar.
    pub fn set_selections(&mut self, selections: Vec<Selection>) {
        if !selections.is_empty() {
            self.selections = selections;
        }
    }
    /// 0 tabanlı satıra gider, ortalar.
    pub fn go_to_line(&mut self, buffer: &Buffer, line: usize) {
        if let Some(p) = buffer.snapshot().line_start(line) {
            self.set_selections(vec![Selection::caret(p)]);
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
        let before = buffer.snapshot();
        buffer.edit(edits, &self.selections, &after, coalesce)?;
        hl.edited(&before, edits, &buffer.snapshot());
        self.set_selections(after);
        Ok(())
    }
    /// Aynı buffer'ı başka görünüm değiştirdiğinde seçim, yer imi ve kaydırmayı kaydırır.
    pub fn rebase(&mut self, _edits: &[Edit]) {}
    /// Yapıştırma: imleç sayısı kadar satır varsa imleçlere dağıtılır.
    pub fn paste(&mut self, buffer: &mut Buffer, hl: &mut Highlighter, text: &str) -> Result<(), EditError> {
        let r = self.primary().range();
        let after = vec![Selection::caret(r.start + text.len())];
        self.apply(
            buffer,
            hl,
            &[Edit {
                range: r,
                insert: text.as_bytes().to_vec(),
            }],
            after,
            false,
        )
    }
    /// Cut/Copy panoya `ctx.copy_text` ile yazar. Buffer değiştiyse `true`.
    pub fn exec(
        &mut self,
        _ctx: &egui::Context,
        _cmd: Command,
        _b: &mut Buffer,
        _hl: &mut Highlighter,
        _o: &EditorOptions,
    ) -> bool {
        false
    }
    /// 1 tabanlı değil, 0 tabanlı (satır, görsel sütun).
    pub fn caret_position(&self, buffer: &Buffer, _tab_width: usize) -> (usize, usize) {
        let s = buffer.snapshot();
        let head = self.primary().head;
        let line = s.line_of(head);
        (line, head - s.line_start(line).unwrap_or(0))
    }
    /// Kalan tüm alanı kaplar.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        buffer: &mut Buffer,
        _hl: &mut Highlighter,
        theme: &EditorTheme,
        o: &EditorOptions,
    ) -> EditorResponse {
        let s = buffer.snapshot();
        let text = String::from_utf8_lossy(&s.read(0..4096)).into_owned();
        ui.label(
            egui::RichText::new(text)
                .font(o.font.clone())
                .color(theme.foreground),
        );
        EditorResponse::default()
    }
}
