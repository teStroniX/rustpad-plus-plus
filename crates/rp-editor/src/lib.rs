//! Büyük dosyalar için sanallaştırılmış egui editör bileşeni.
//! ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
mod align;
mod brackets;
mod caches;
mod columns;
mod commands;
mod folds;
mod geo;
mod guides;
mod input;
mod layout;
mod levels;
mod mapping;
mod metrics;
mod minimap;
mod mouse;
mod nav;
mod paint;
mod rows;
mod scroll;
mod scrollbar;
mod selection;
mod state;
mod unit;
mod widget;

#[cfg(test)]
mod ui_tests;

pub use align::{DiffKind, DiffLayer, sync_scroll};
pub use mapping::EditSpan;
pub use rows::Hidden;

use egui::Color32;
use rp_syntax::{Highlighter, TokenKind};
use rp_text::{Buffer, Edit, EditError, Eol, Selection};
use std::ops::Range;
use std::sync::Arc;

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
    pub diff: DiffColors,
    /// Günlük satırları: hata, uyarı, ayrıntı.
    pub levels: [Color32; 3],
    /// `TokenKind::ALL` sırasıyla.
    pub tokens: [Color32; TokenKind::ALL.len()],
}

impl EditorTheme {
    pub fn token(&self, k: TokenKind) -> Color32 {
        self.tokens[k as usize]
    }
}

/// Karşılaştırma renkleri; satır zeminleri ve satır içi farklar.
#[derive(Clone, Copy, Debug)]
pub struct DiffColors {
    pub added: Color32,
    pub removed: Color32,
    pub changed: Color32,
    pub inner: Color32,
    /// Karşı tarafta olan satırların yerindeki boşluk.
    pub gap: Color32,
    /// Kaydırma çubuğundaki işaretler: eklenen, silinen, değişen.
    pub ticks: [Color32; 3],
}

impl DiffColors {
    pub(crate) fn line(&self, k: DiffKind) -> Color32 {
        match k {
            DiffKind::Added => self.added,
            DiffKind::Removed => self.removed,
            DiffKind::Changed => self.changed,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditorOptions {
    pub font: egui::FontId,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    /// Blokları kapatıp açan oklar.
    pub folding: bool,
    /// Günlük satırları düzeylerine (hata, uyarı) göre boyanır.
    pub log_levels: bool,
    /// Girinti düzeylerinin renkli dikey çizgileri.
    pub indent_guides: bool,
    pub line_numbers: bool,
    pub minimap: bool,
    pub read_only: bool,
    /// Belgenin sonu görünürken alan küçülürse son yine görünür kalır.
    pub stick_to_end: bool,
    pub eol: Eol,
    /// Yazı tipi dosyası değiştikçe artar; adı aynı kalsa da ölçüler yenilenir.
    pub font_version: u32,
    /// Satır yüksekliğinin yazı tipininkine oranı.
    pub line_height: f32,
    pub highlight_line: bool,
    pub caret_blink: bool,
    pub caret_width: f32,
    /// Bu sütunda dikey çizgi; 0 ise yok.
    pub ruler: usize,
    /// Yeni satır öncekinin girintisiyle başlar.
    pub auto_indent: bool,
    /// Açılan ayraç ve tırnak kapanışıyla birlikte yazılır.
    pub auto_close: bool,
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
    /// İmlecin bloğunu kapatır; başlığı kapalı bir bloğunkiyse açar.
    ToggleFold,
    FoldAll,
    UnfoldAll,
}

#[derive(Clone, Debug, Default)]
pub struct EditorResponse {
    pub changed: bool,
    pub focused: bool,
    /// Ctrl+tekerlek; +1 / -1 adım.
    pub zoom_steps: i32,
    /// Yazma, yapıştırma veya başka bir düzenleme indeks bitmediği için reddedildi.
    pub rejected: bool,
    /// Son yazılan karakter bir sözcüğe aitti.
    pub typed: bool,
    /// Kenardaki değişiklik işareti tıklanan satır.
    pub change: Option<usize>,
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
    diff: Option<Arc<DiffLayer>>,
    changes: Option<Arc<DiffLayer>>,
    folds: folds::Folds,
    /// Süzmede görünmeyen satırlar.
    filter: Option<Arc<Hidden>>,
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
            diff: None,
            changes: None,
            folds: Default::default(),
            filter: None,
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
    /// Eklenen metinleri kopyalar; yalnızca konumlar gerekiyorsa `take_edit_spans` ucuzdur.
    pub fn take_edits(&mut self) -> Vec<Vec<Edit>> {
        let log = self.state.log.as_mut().map(std::mem::take).unwrap_or_default();
        log.iter().map(state::Step::edits).collect()
    }
    /// `take_edits` gibi, ama metin kopyalamadan. İkisi aynı birikimi boşaltır.
    pub fn take_edit_spans(&mut self) -> Vec<Vec<EditSpan>> {
        let log = self.state.log.as_mut().map(std::mem::take).unwrap_or_default();
        log.into_iter().map(|s| s.spans).collect()
    }
    /// `rebase` ile aynı; `take_edit_spans` adımları için.
    pub fn rebase_spans(&mut self, spans: &[EditSpan]) {
        self.shift(spans, true);
        self.state.rebased = true;
    }
    /// Son karede çizilen bayt aralığı; ilk kareden önce boştur. Çok uzun satırda yalnız görünen
    /// sütunları (ve küçük bir payı) kapsar. Ekranda böyle bir satırın altında başka satırlar da
    /// varsa ilk parçayı verir; tümü için `visible_ranges`.
    pub fn visible_range(&self) -> Range<usize> {
        self.visible_ranges().first().cloned().unwrap_or_default()
    }
    /// Çizilen tüm bayt aralıkları: sıralı ve ayrık. Çoğu zaman tek öğedir.
    pub fn visible_ranges(&self) -> &[Range<usize>] {
        &self.caches.frame.visible
    }
    /// Seçim çok büyük olduğu için yapılmayan `Indent`/`Outdent`; uygulama arka planda çalıştırmalıdır.
    /// `exec` ve `ui` sonrasında sorulur.
    pub fn take_deferred(&mut self) -> Option<Command> {
        self.state.deferred.take()
    }
}
