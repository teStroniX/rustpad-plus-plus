//! Görünümün iç durumu ve konumları güncel tutan işlemler.
use crate::mapping::{Change, EditSpan, Mapper};
use crate::mouse::Mouse;
use crate::{Command, EditorView, nav, selection};
use rp_syntax::Highlighter;
use rp_text::{Buffer, Edit, EditError, Eol, Selection, Snapshot};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reveal {
    Nearest,
    Center,
    /// `Center` gibi, ama satırın üstündeki uzun boşluğun başı görünür.
    Gap,
    /// Belgenin sonu; imleç yerinde kalır.
    End,
}

/// egui kimliği. Kopyalanan görünüm (bölünmüş ekran) yeni kimlik alır.
#[derive(Debug)]
pub struct ViewId(u64);

impl Default for ViewId {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
impl Clone for ViewId {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl ViewId {
    pub fn egui(&self) -> egui::Id {
        egui::Id::unique(("rp-editor", self.0))
    }
}

/// Düşey konum en üst görsel satırın bayt başı + satır kesri; dev belgelerde de tam doğrudur.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub top: usize,
    pub frac: f64,
    pub x: f64,
}

/// Çizilen parçalar arasındaki bundan uzun boşluk (bayt) görünür aralığı böler.
const VISIBLE_GAP: usize = 64 * 1024;
/// Görünen sütunların iki yanına eklenen pay (bayt).
const VISIBLE_MARGIN: usize = 256;

/// Çizilen satır dilimlerini (dilim, satır) payla genişletip yakın olanları birleştirir.
pub(crate) fn visible_ranges(
    s: &Snapshot,
    rows: impl Iterator<Item = (Range<usize>, Range<usize>)>,
) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for (r, line) in rows {
        let mut start = r.start.saturating_sub(VISIBLE_MARGIN).max(line.start);
        let mut end = (r.end + VISIBLE_MARGIN).min(line.end);
        // Uçlar karakter ortasına düşmesin.
        let inside = |p: usize| s.read(p..p + 1).first().is_some_and(|b| b & 0xc0 == 0x80);
        while start < r.start && inside(start) {
            start += 1;
        }
        while end > r.end && inside(end) {
            end -= 1;
        }
        match out.last_mut() {
            Some(l) if start <= l.end + VISIBLE_GAP => l.end = l.end.max(end),
            _ => out.push(start..end),
        }
    }
    out
}

/// Bir düzenleme adımı ve sonrasındaki belge.
#[derive(Clone)]
pub struct Step {
    pub spans: Vec<EditSpan>,
    after: Snapshot,
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.spans.fmt(f)
    }
}

impl Step {
    /// Eklenen metinleri sonraki görüntüden okur.
    pub fn edits(&self) -> Vec<Edit> {
        let mut delta = 0isize;
        self.spans
            .iter()
            .map(|e| {
                let start = e.range.start.saturating_add_signed(delta);
                delta += e.inserted as isize - e.range.len() as isize;
                Edit {
                    range: e.range.clone(),
                    insert: self.after.read(start..start + e.inserted),
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct State {
    pub id: ViewId,
    pub scroll: Scroll,
    /// Görünüme sığan satır; karşılaştırılan diğer görünümünki.
    pub page: f64,
    pub pair_rows: Option<f64>,
    /// Dikey hareketin korunan x konumları; boşsa geçersiz.
    pub goals: Vec<f64>,
    pub reveal: Option<Reveal>,
    pub pending_line: Option<usize>,
    pub want_focus: bool,
    pub eol: Option<Eol>,
    pub overwrite: bool,
    /// Süren IME bileşimi.
    pub ime: Option<String>,
    pub mouse: Mouse,
    /// Yanıp sönmenin başlangıcı; `None` ise bu karede yeniden başlar.
    pub blink: Option<f64>,
    /// Seçimlerin doğrulandığı sürüm.
    pub checked: Option<u64>,
    /// Önbelleklerin ait olduğu sürüm.
    pub revision: Option<u64>,
    pub rebased: bool,
    /// Biriken düzenlemeler. Metin kopyalanmaz; gerekirse sonraki görüntüden okunur.
    pub log: Option<Vec<Step>>,
    /// Satır içi yapılamayacak kadar büyük komut.
    pub deferred: Option<Command>,
    /// Makro kaydı açıkken işlenen girdiler.
    pub recorded: Option<Vec<egui::Event>>,
    /// Kopyalanan metin saklanır; pano ancak kare bitince değişir.
    pub keep_copies: bool,
    pub copied: Option<String>,
    /// Bu karede son olarak bir sözcük karakteri yazıldı.
    pub typed: bool,
    /// Bu karede bir düzenleme indeks bitmediği için reddedildi.
    pub rejected: bool,
    /// Son karedeki metin alanı.
    pub view: egui::Vec2,
    pub wrap: Option<f64>,
    pub content_w: f64,
    pub zoom: f32,
    /// Son bilinen sekme genişliği.
    pub tab: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            id: Default::default(),
            scroll: Default::default(),
            page: 1.0,
            pair_rows: None,
            goals: vec![],
            reveal: None,
            pending_line: None,
            want_focus: false,
            eol: None,
            overwrite: false,
            ime: None,
            mouse: Default::default(),
            blink: None,
            checked: None,
            revision: None,
            rebased: false,
            log: None,
            deferred: None,
            recorded: None,
            keep_copies: false,
            copied: None,
            typed: false,
            rejected: false,
            view: egui::vec2(800.0, 600.0),
            wrap: None,
            content_w: 0.0,
            zoom: 0.0,
            tab: 4,
        }
    }
}

impl EditorView {
    /// Seçimleri yerleştirir (sıralar, birleştirir); kaydırmaya dokunmaz.
    pub(crate) fn place(&mut self, mut sels: Vec<Selection>, mut goals: Vec<f64>, primary: usize) {
        self.primary = selection::normalize(&mut sels, &mut goals, primary);
        self.selections = sels;
        self.state.goals = goals;
        self.state.blink = None;
    }

    pub(crate) fn apply_impl(
        &mut self,
        buffer: &mut Buffer,
        hl: &mut Highlighter,
        edits: &[Edit],
        mut after: Vec<Selection>,
        coalesce: bool,
    ) -> Result<(), EditError> {
        let before = buffer.snapshot();
        let old = selection::primary_last(&self.selections, self.primary);
        if after.is_empty() {
            let m = Mapper::new(edits);
            after = old.iter().map(|s| map_selection(&m, *s)).collect();
        }
        let last = after.len() - 1;
        let p = selection::normalize(&mut after, &mut vec![], last);
        let after = selection::primary_last(&after, p);
        if let Err(e) = buffer.edit(edits, &old, &after, coalesce) {
            self.state.rejected |= e == EditError::NotReady;
            return Err(e);
        }
        let now = buffer.snapshot();
        hl.edited(&before, edits, &now);
        self.edited(edits, &now);
        self.set_selections(after);
        self.check(&now);
        Ok(())
    }

    /// Geri al/yinele.
    pub(crate) fn history(&mut self, buffer: &mut Buffer, hl: &mut Highlighter, undo: bool) -> bool {
        let before = buffer.snapshot();
        let Some(out) = (if undo { buffer.undo() } else { buffer.redo() }) else {
            return false;
        };
        let now = buffer.snapshot();
        hl.edited(&before, &out.edits, &now);
        self.edited(&out.edits, &now);
        self.set_selections(out.selections);
        self.check(&now);
        true
    }

    fn edited(&mut self, edits: &[Edit], now: &Snapshot) {
        self.shift(edits, false);
        self.state.revision = Some(now.revision());
        self.refresh_hidden(now);
        if let Some(log) = self.state.log.as_mut().filter(|_| !edits.is_empty()) {
            log.push(Step {
                spans: edits.iter().map(EditSpan::from).collect(),
                after: now.clone(),
            });
        }
    }

    /// Konumları düzenlemelere göre kaydırır.
    pub(crate) fn shift<E: Change>(&mut self, edits: &[E], selections: bool) {
        if edits.is_empty() {
            return;
        }
        let m = Mapper::new(edits);
        if selections {
            let sels = self.selections.iter().map(|s| map_selection(&m, *s)).collect();
            self.place(sels, vec![], self.primary);
            self.state.checked = None;
        }
        m.bookmarks(&mut self.bookmarks);
        self.folds.shift(&m);
        self.active_match = m.matches(&mut self.matches, self.active_match);
        self.state.scroll.top = m.map(self.state.scroll.top, false);
        self.caches.columns.edited(&m);
        for r in &mut self.caches.frame.visible {
            // Büyük ekleme aralığı şişirmesin; sonraki kare doğrusunu yazar.
            let cap = r.len().max(VISIBLE_GAP);
            let start = m.map(r.start, false);
            *r = start..m.map(r.end, true).clamp(start, start + cap);
        }
    }

    /// Kare başında: buffer'ı başkası değiştirdiyse önbellekleri ve konumları onarır.
    pub(crate) fn sync(&mut self, s: &Snapshot) {
        let rev = Some(s.revision());
        if self.state.revision != rev {
            if !std::mem::take(&mut self.state.rebased) {
                self.caches.columns.clear();
                self.validate_folds(s);
            }
            self.state.revision = rev;
        }
        self.state.rebased = false;
        self.refresh_hidden(s);
        self.check(s);
    }

    /// Seçimleri belge sınırlarına ve parça sınırlarına oturtur.
    pub(crate) fn check(&mut self, s: &Snapshot) {
        if self.state.checked == Some(s.revision()) {
            return;
        }
        self.state.checked = Some(s.revision());
        let fix = |p: usize| nav::snap_up(s, p);
        if self
            .selections
            .iter()
            .any(|x| fix(x.anchor) != x.anchor || fix(x.head) != x.head)
        {
            let v = self
                .selections
                .iter()
                .map(|x| Selection {
                    anchor: fix(x.anchor),
                    head: fix(x.head),
                })
                .collect();
            self.place(v, vec![], self.primary);
        }
    }

    /// `pos`'un görsel sütunu. Dev satırda denetim noktaları ya da tahmin kullanılır.
    pub(crate) fn column(&self, s: &Snapshot, r: &Range<usize>, pos: usize, tab: usize) -> u64 {
        let pos = pos.clamp(r.start, r.end);
        if pos - r.start <= 1 << 16 {
            nav::cols(s, r.start..pos, 0, tab.max(1))
        } else {
            self.caches.columns.col_of(s, r, pos - r.start)
        }
    }
}

/// Başka yerden gelen düzenlemede seçim büyümez, imleç yerinde kalır.
fn map_selection<E: Change>(m: &Mapper<E>, s: Selection) -> Selection {
    if s.is_empty() {
        return Selection::caret(m.map(s.head, false));
    }
    let r = s.range();
    let start = m.map(r.start, true);
    let end = m.map(r.end, false).max(start);
    if s.head < s.anchor {
        Selection {
            anchor: end,
            head: start,
        }
    } else {
        Selection {
            anchor: start,
            head: end,
        }
    }
}
