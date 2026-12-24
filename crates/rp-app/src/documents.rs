//! Belgeler, sekmeler ve bölmeler. Pencereden bağımsız mantık.
use crate::diff;
use crate::vault::{Secret, plain_path};
use rp_editor::{EditSpan, EditorView};
use rp_syntax::{Highlighter, Language};
use rp_text::{
    Buffer, Edit, EditError, Encoding, Eol, FileFormat, FileStamp, LoadedFile, Selection, Snapshot,
};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Oturumlar arasında da benzersiz, rastgele kimlik.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u64);

impl DocId {
    pub fn random() -> Self {
        // RandomState her örnekte farklı tohum verir.
        let mut h = std::hash::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            h.write_u128(d.as_nanos());
        }
        Self(h.finish())
    }
}

/// Belli bir içeriği tanımlar. Buffer yeniden yüklenince sürüm sayacı sıfırlanabildiği için
/// `generation` da gerekir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocKey {
    pub id: DocId,
    pub generation: u32,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub struct SaveTicket {
    pub revision: u64,
    pub format: FileFormat,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskAlert {
    Changed(FileStamp),
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupRef {
    pub file: String,
    pub generation: u32,
    pub revision: u64,
}

/// Açılacak yolda dosya yoksa ne yapılacağı.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IfMissing {
    #[default]
    Error,
    /// Yol adıyla yeni belge (komut satırı, sürükle bırak).
    Create,
    /// Son dosyalardan silinir.
    Forget,
    /// Kapatılmış dosyayı yeniden açma: sıradaki denenir.
    Skip,
}

/// Metni değiştiren bir satır sonu dönüşümü; geri alma ve yineleme bu sürümler arasında geçer.
#[derive(Clone, Copy, Debug)]
struct EolStep {
    before: (u64, Eol),
    after: (u64, Eol),
}

/// Toplu değiştirmede kesin bilinen konumlar; geri alma ve yinelemede de kullanılır.
struct Moves {
    before: u64,
    after: u64,
    pairs: Vec<(usize, usize)>,
}

/// Karşılaştırmak için açılan eski sürüm.
pub struct OldVersion {
    pub name: String,
    /// Commit'in kısa adı; `None` ise son commit.
    pub commit: Option<String>,
}

pub struct Document {
    pub id: DocId,
    pub generation: u32,
    pub path: Option<PathBuf>,
    pub canonical: Option<PathBuf>,
    /// Adsız belgenin sıra numarası.
    pub untitled: u32,
    pub buffer: Buffer,
    pub format: FileFormat,
    /// Diskteki biçim; farklıysa belge değişmiş sayılır.
    pub saved_format: FileFormat,
    /// Diskte en son görülen hal. Yol var ama damga yoksa dosya henüz oluşturulmamıştır.
    pub stamp: Option<FileStamp>,
    pub hl: Highlighter,
    pub language_manual: bool,
    /// Yükleniyor veya yeniden yükleniyor; bu sırada salt okunurdur.
    pub loading: bool,
    /// İçeriği en az bir kez geldi.
    pub opened: bool,
    /// Kullanıcının elle seçtiği kodlama; yeniden yüklemede korunur.
    pub encoding_manual: Option<Encoding>,
    pub saving: Option<SaveTicket>,
    /// Süren kayıt bitince yazılacak yol.
    pub save_again: Option<PathBuf>,
    pub close_after_save: bool,
    pub alert: Option<DiskAlert>,
    /// Bu uyarı için pencere açıldı; uyarı kapanana dek yeniden sorulmaz.
    pub asked: bool,
    pub backup: Option<BackupRef>,
    pub if_missing: IfMissing,
    eol_steps: Vec<EolStep>,
    moves: Vec<Moves>,
    /// Dosya bu kodlamada birebir geri yazılamıyor; ilk kayıttan önce sorulur.
    pub lossy: bool,
    /// Dosya bu parolayla şifreli; kaydederken yine şifrelenir.
    pub secret: Option<Arc<Secret>>,
    /// İçeriği için parola soruluyor.
    pub locked: bool,
    /// Son denemede kullanıcının yazdığı parola kullanıldı.
    pub tried: bool,
    /// Dosyası şifreleniyor ya da şifresi kaldırılıyor.
    pub sealing: bool,
    /// Dosya canlı takip ediliyor: sonuna eklenenler görünür, belge salt okunurdur.
    pub follow: bool,
    /// Bu addaki dosyanın son commit'teki hali; geçici ve salt okunur.
    pub base_of: Option<OldVersion>,
    /// Dosyanın yeni bölümü okunuyor.
    pub growing: bool,
    /// Aralarında yalnızca sona ekleme yapılmış sürümler.
    grown: Option<(u64, u64)>,
    /// Son eklemelerden önceki sürümler ve uzunlukları.
    grown_from: Vec<(u64, usize)>,
}

impl Document {
    pub fn new(untitled: u32) -> Self {
        Self {
            id: DocId::random(),
            generation: 0,
            path: None,
            canonical: None,
            untitled,
            buffer: Buffer::default(),
            format: FileFormat::default(),
            saved_format: FileFormat::default(),
            stamp: None,
            hl: Highlighter::new(rp_syntax::PLAIN_TEXT),
            language_manual: false,
            loading: false,
            opened: true,
            encoding_manual: None,
            saving: None,
            save_again: None,
            close_after_save: false,
            alert: None,
            asked: false,
            backup: None,
            if_missing: IfMissing::Error,
            eol_steps: vec![],
            moves: vec![],
            lossy: false,
            secret: None,
            locked: false,
            tried: false,
            sealing: false,
            follow: false,
            base_of: None,
            growing: false,
            grown: None,
            grown_from: vec![],
        }
    }
    pub fn key(&self) -> DocKey {
        DocKey {
            id: self.id,
            generation: self.generation,
            revision: self.buffer.snapshot().revision(),
        }
    }
    pub fn is_dirty(&self) -> bool {
        !self.loading && (self.buffer.is_dirty() || self.format != self.saved_format)
    }
    /// Kullanıcının dokunmadığı boş adsız belge; dosya açılınca yerini bırakır.
    pub fn is_pristine(&self) -> bool {
        self.path.is_none() && !self.loading && !self.is_dirty() && self.buffer.snapshot().is_empty()
    }
    pub fn file_name(&self) -> Option<String> {
        let p = self.path.as_ref()?;
        Some(
            p.file_name()
                .map_or_else(|| p.to_string_lossy(), |n| n.to_string_lossy())
                .into_owned(),
        )
    }
    /// İçeriği değiştirir; eski sonuçlar (arama vb.) `generation` ile geçersizleşir.
    pub fn replace_content(&mut self, file: LoadedFile) {
        self.buffer = file.buffer;
        self.format = file.format;
        self.saved_format = file.format;
        self.stamp = Some(file.stamp);
        self.eol_steps.clear();
        self.moves.clear();
        self.growing = false;
        self.grown = None;
        self.grown_from.clear();
        self.lossy = file.lossy;
        self.generation += 1;
        self.loading = false;
        self.opened = true;
        self.alert = None;
        self.reset_language();
    }
    /// Metni şu an değiştirilemez.
    pub fn read_only(&self) -> bool {
        self.loading || self.follow || self.base_of.is_some()
    }
    /// Takip edilen dosyaya eklenenleri belgenin sonuna koyar.
    pub fn append(&mut self, a: rp_text::Appended) -> Result<Edit, EditError> {
        let before = self.buffer.snapshot();
        let edit = self.buffer.append(a.text)?;
        let after = self.buffer.snapshot();
        self.hl.edited(&before, std::slice::from_ref(&edit), &after);
        let first = self.grown.filter(|g| g.1 == before.revision()).map(|g| g.0);
        self.grown = Some((first.unwrap_or(before.revision()), after.revision()));
        // Süzme birkaç eklemeden daha geride kalırsa baştan tarar.
        if self.grown_from.len() == 64 {
            self.grown_from.remove(0);
        }
        self.grown_from.push((before.revision(), before.len()));
        self.stamp = Some(a.stamp);
        self.alert = None;
        Ok(edit)
    }
    /// `old` sürümünden beri yalnızca sona mı eklendi?
    pub fn only_grew(&self, old: DocKey) -> bool {
        let now = self.key();
        old.generation == now.generation
            && self
                .grown
                .is_some_and(|(a, b)| (a..=b).contains(&old.revision) && b == now.revision)
    }
    /// `only_grew` ise `old` sürümünün son satırı; oradan sonrası yenidir.
    pub fn grown_line(&self, old: DocKey) -> usize {
        let len = self.grown_from.iter().find(|g| g.0 == old.revision);
        len.map_or(0, |g| self.buffer.snapshot().line_of(g.1))
    }
    /// Dosya adı ve ilk satıra göre dili seçer; elle seçilmişse korur ama renklendiriciyi yeniler.
    pub fn reset_language(&mut self) {
        let lang = if self.language_manual {
            self.hl.language()
        } else {
            rp_syntax::detect(
                self.path.as_deref().map(plain_path),
                &first_line(&self.buffer.snapshot()),
            )
        };
        self.hl = Highlighter::new(lang);
    }
    /// Satır sonu biçimini seçer; `before` dönüşümden önceki sürümdür.
    pub fn set_eol(&mut self, eol: Eol, before: u64) {
        let now = self.buffer.snapshot().revision();
        if now != before {
            self.eol_steps.push(EolStep {
                before: (before, self.format.eol),
                after: (now, eol),
            });
        }
        self.format.eol = eol;
    }
    /// Geri alma/yineleme bir dönüşümün üzerinden geçtiyse biçim de metne uyar. CR bellekte LF
    /// tutulduğu için içerikten anlaşılamaz.
    pub fn follow_eol(&mut self, before: u64) {
        let now = self.buffer.snapshot().revision();
        for s in &mut self.eol_steps {
            let (left, reached) = if (s.before.0, s.after.0) == (before, now) {
                (&mut s.before, &s.after)
            } else if (s.after.0, s.before.0) == (before, now) {
                (&mut s.after, &s.before)
            } else {
                continue;
            };
            // Metni değiştirmeyen LF <-> CR seçimi bu arada yapılmış olabilir.
            left.1 = self.format.eol;
            self.format.eol = reached.1;
            return;
        }
    }
    pub fn add_moves(&mut self, before: u64, mut pairs: Vec<(usize, usize)>) {
        let after = self.buffer.snapshot().revision();
        if !pairs.is_empty() {
            pairs.sort_unstable();
            pairs.dedup_by_key(|p| p.0);
            self.moves.push(Moves { before, after, pairs });
        }
    }
    /// `before` sürümünden şimdikine geçişte kesin bilinen konumlar.
    pub fn moves_from(&self, before: u64) -> Vec<(usize, usize)> {
        let now = self.buffer.snapshot().revision();
        for m in &self.moves {
            if (m.before, m.after) == (before, now) {
                return m.pairs.clone();
            }
            if (m.after, m.before) == (before, now) {
                let mut p: Vec<_> = m.pairs.iter().map(|&(a, b)| (b, a)).collect();
                p.sort_unstable();
                p.dedup_by_key(|p| p.0);
                return p;
            }
        }
        vec![]
    }
    pub fn set_language(&mut self, lang: Language) {
        self.language_manual = true;
        self.hl = Highlighter::new(lang);
    }
    /// Diskteki içerikle bağını koparır; geri alma başa dönse bile kirli kalır.
    pub fn force_dirty(&mut self) {
        self.buffer.mark_saved(u64::MAX);
    }

    /// Kaydetmeyi başlatır; yazılacak görüntüyü döndürür. Süren kayıt varsa bitince tekrarlanır.
    pub fn begin_save(&mut self, path: PathBuf) -> Option<Snapshot> {
        if self.loading {
            return None;
        }
        if self.saving.is_some() {
            self.save_again = Some(path);
            return None;
        }
        let s = self.buffer.snapshot();
        self.saving = Some(SaveTicket {
            revision: s.revision(),
            format: self.format,
            path,
        });
        Some(s)
    }
    /// Kayıt başarılı: yalnızca yazılan sürüm temiz sayılır. Yeniden kaydetmek gerekiyorsa
    /// yolunu döndürür.
    pub fn finish_save(&mut self, stamp: FileStamp) -> Option<PathBuf> {
        let t = self.saving.take()?;
        self.buffer.mark_saved(t.revision);
        self.saved_format = t.format;
        self.lossy = false;
        self.stamp = Some(stamp);
        self.alert = None;
        if self.path.as_ref() != Some(&t.path) {
            self.path = Some(t.path);
            self.canonical = None;
            self.base_of = None;
            if !self.language_manual {
                self.reset_language();
            }
        }
        let again = self.save_again.take()?;
        (self.is_dirty() || self.path.as_ref() != Some(&again)).then_some(again)
    }
    /// Kayıt başarısız. Bu sırada başka yola kaydetme istenmişse o yolu döndürür; o kayıt
    /// başarısız olandan bağımsızdır.
    pub fn fail_save(&mut self) -> Option<PathBuf> {
        let failed = self.saving.take().map(|t| t.path);
        let again = self.save_again.take().filter(|p| Some(p) != failed.as_ref());
        if again.is_none() {
            self.close_after_save = false;
        }
        again
    }
}

fn first_line(s: &Snapshot) -> String {
    let head = s.read(0..1024);
    let end = head.iter().position(|&b| b == b'\n').unwrap_or(head.len());
    String::from_utf8_lossy(&head[..end])
        .trim_end_matches('\r')
        .to_owned()
}

/// İndeks veya yükleme bitince gidilecek yer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goto {
    /// 0 tabanlı satır ve bayt sütunu.
    Line(usize, usize),
    /// 0 tabanlı satır ve durum çubuğundaki gibi görsel sütun.
    Column(usize, usize),
    /// Aralık, içerik satırla tutmazsa satıra düşülür.
    Range(std::ops::Range<usize>, usize),
    /// Oturumdan gelen seçim; kullanıcı bu arada imleci oynattıysa uygulanmaz.
    Select(Selection),
}

pub struct Tab {
    pub doc: DocId,
    pub view: EditorView,
    pub goto: Option<Goto>,
    /// Görünüme en son verilen arama vurgularının sürümü.
    pub matches_seen: u64,
    /// İçerik hazır olunca konacak yer imleri.
    pub marks: Option<Marks>,
    /// Yalnızca aranan metni içeren satırları gösteren süzgeç.
    pub filter: Option<crate::filter::LineFilter>,
    /// Markdown önizlemesi.
    pub preview: crate::ui::preview::Preview,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marks {
    /// Oturumdan gelen bayt konumları.
    Bytes(Vec<usize>),
    /// Yeniden yüklemede korunan satırlar.
    Lines(Vec<usize>),
}

impl Tab {
    pub fn new(doc: DocId) -> Self {
        let mut view = EditorView::default();
        view.track_edits(true);
        Self {
            doc,
            view,
            goto: None,
            matches_seen: 0,
            marks: None,
            filter: None,
            preview: Default::default(),
        }
    }
    fn resolve_marks(&mut self, s: &Snapshot) {
        let ready = s.index_ready();
        match self.marks.take() {
            // Dosya dışarıda değiştiyse satır başına denk gelmeyenler atılır.
            Some(Marks::Bytes(mut b)) => {
                b.retain(|&p| p == 0 || (p <= s.len() && s.byte_at(p - 1) == Some(b'\n')));
                self.view.set_bookmarks(b);
            }
            Some(Marks::Lines(l)) if ready => {
                let b = l.into_iter().filter_map(|l| s.line_start(l)).collect();
                self.view.set_bookmarks(b);
            }
            other => self.marks = other,
        }
    }
    /// Bekleyen konuma gider; satır henüz indekslenmediyse bekler.
    pub fn resolve_goto(&mut self, doc: &Document, tab_width: usize) {
        if doc.loading {
            return;
        }
        let s = doc.buffer.snapshot();
        self.resolve_marks(&s);
        let Some(g) = self.goto.take() else { return };
        let line = match &g {
            Goto::Range(r, line) => {
                let at_line = s.line_start(*line).is_some() && s.line_of(r.start) == *line;
                if at_line && r.end <= s.len() {
                    self.view.go_to_line(&doc.buffer, *line);
                    self.view.set_selections(vec![Selection {
                        anchor: r.start,
                        head: r.end,
                    }]);
                    return;
                }
                *line
            }
            Goto::Line(line, _) | Goto::Column(line, _) => *line,
            Goto::Select(sel) => {
                if self.view.primary() != Selection::default() {
                    return;
                }
                let sel = Selection {
                    anchor: diff::clamp_pos(&s, sel.anchor),
                    head: diff::clamp_pos(&s, sel.head),
                };
                let line = s.line_of(sel.head);
                if !s.index_ready() && line + 1 >= s.line_count() {
                    self.goto = Some(g);
                } else if sel != Selection::default() {
                    self.view.go_to_line(&doc.buffer, line);
                    self.view.set_selections(vec![sel]);
                }
                return;
            }
        };
        if line >= s.line_count() && !s.index_ready() {
            self.goto = Some(g);
            return;
        }
        let line = line.min(s.line_count() - 1);
        self.view.go_to_line(&doc.buffer, line);
        let Some(r) = s.line_range(line) else { return };
        let pos = match g {
            Goto::Line(_, col) if col > 0 => diff::clamp_pos(&s, (r.start + col).min(r.end)),
            Goto::Column(_, col) if col > 0 => column_pos(&doc.buffer, &s, r, col, tab_width),
            _ => return,
        };
        self.view.set_selections(vec![Selection::caret(pos)]);
    }
}

/// Görsel sütunu `col`u aşmayan son konum. Editörün kendi sütun hesabı kullanılır ki durum
/// çubuğuyla hep aynı olsun.
fn column_pos(
    buffer: &Buffer,
    s: &Snapshot,
    r: std::ops::Range<usize>,
    col: usize,
    tab_width: usize,
) -> usize {
    let mut probe = EditorView::default();
    let mut fits = |p: usize| {
        probe.set_selections(vec![Selection::caret(diff::clamp_pos(s, p))]);
        probe.caret_position(buffer, tab_width).1 <= col
    };
    // Uzun satırın tamamı taranmasın diye üst sınır sütuna göre büyütülür.
    let mut step = col.saturating_mul(4).saturating_add(64);
    let mut hi = r.start.saturating_add(step).min(r.end);
    while hi < r.end && fits(hi) {
        step = step.saturating_mul(4);
        hi = r.start.saturating_add(step).min(r.end);
    }
    let mut lo = r.start;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    diff::clamp_pos(s, lo)
}

#[derive(Default)]
pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Pane {
    pub fn position(&self, id: DocId) -> Option<usize> {
        self.tabs.iter().position(|t| t.doc == id)
    }
}

pub struct Workspace {
    pub docs: BTreeMap<DocId, Document>,
    /// Bir veya iki bölme; kapanışlar dışında hiçbiri boş değildir.
    pub panes: Vec<Pane>,
    pub focused: usize,
    /// Sol bölmenin genişlik oranı.
    pub ratio: f32,
    /// Yeni belgelerin kodlaması ve satır sonu.
    pub new_format: FileFormat,
}

impl Default for Workspace {
    fn default() -> Self {
        let mut w = Self {
            docs: BTreeMap::new(),
            panes: vec![Pane::default()],
            focused: 0,
            ratio: 0.5,
            new_format: FileFormat::default(),
        };
        w.new_untitled();
        w
    }
}

impl Workspace {
    pub fn new_untitled(&mut self) -> DocId {
        // Boştaki en küçük numara.
        let n = (1..)
            .find(|n| !self.docs.values().any(|d| d.path.is_none() && d.untitled == *n))
            .unwrap_or(1);
        let mut doc = Document::new(n);
        (doc.format, doc.saved_format) = (self.new_format, self.new_format);
        self.add(doc)
    }
    /// Dokunulmamış boş belgeler de yeni biçime geçer.
    pub fn set_new_format(&mut self, f: FileFormat) {
        self.new_format = f;
        for d in self.docs.values_mut().filter(|d| d.is_pristine()) {
            (d.format, d.saved_format) = (f, f);
        }
    }
    /// Belgeyi odaktaki bölmede, etkin sekmenin sağında açar.
    pub fn add(&mut self, doc: Document) -> DocId {
        let id = doc.id;
        self.docs.insert(id, doc);
        let pane = &mut self.panes[self.focused];
        let at = (pane.active + 1).min(pane.tabs.len());
        pane.tabs.insert(at, Tab::new(id));
        pane.active = at;
        id
    }
    pub fn active_tab(&self) -> Option<&Tab> {
        let p = &self.panes[self.focused];
        p.tabs.get(p.active)
    }
    pub fn active_id(&self) -> Option<DocId> {
        self.active_tab().map(|t| t.doc)
    }
    pub fn active_doc(&self) -> Option<&Document> {
        self.docs.get(&self.active_id()?)
    }
    /// Etkin sekme ve belgesi birlikte.
    pub fn active(&self) -> Option<(&Tab, &Document)> {
        Some((self.active_tab()?, self.active_doc()?))
    }
    pub fn active_mut(&mut self) -> Option<(&mut Tab, &mut Document)> {
        let p = &mut self.panes[self.focused];
        let tab = p.tabs.get_mut(p.active)?;
        let doc = self.docs.get_mut(&tab.doc)?;
        Some((tab, doc))
    }
    pub fn tabs_of(&mut self, id: DocId) -> impl Iterator<Item = &mut Tab> {
        self.panes
            .iter_mut()
            .flat_map(|p| p.tabs.iter_mut())
            .filter(move |t| t.doc == id)
    }
    pub fn view_count(&self, id: DocId) -> usize {
        self.panes.iter().filter(|p| p.position(id).is_some()).count()
    }
    pub fn find_path(&self, path: &Path) -> Option<DocId> {
        let k = path_key(path);
        self.docs
            .values()
            .find(|d| {
                [&d.path, &d.canonical]
                    .into_iter()
                    .flatten()
                    .any(|p| path_key(p) == k)
            })
            .map(|d| d.id)
    }
    /// Belgeyi gösterir; önce odaktaki bölmeye bakar.
    pub fn focus(&mut self, id: DocId) -> bool {
        let n = self.panes.len();
        for i in 0..n {
            let pane = (self.focused + i) % n;
            if let Some(t) = self.panes[pane].position(id) {
                self.focused = pane;
                self.panes[pane].active = t;
                return true;
            }
        }
        false
    }
    /// Sekmeyi kapatır; belgenin başka görünümü kalmadıysa belgeyi de döndürür.
    pub fn close_view(&mut self, pane: usize, index: usize) -> Option<Document> {
        let p = &mut self.panes[pane];
        if index >= p.tabs.len() {
            return None;
        }
        let id = p.tabs.remove(index).doc;
        if p.active > index || p.active >= p.tabs.len() {
            p.active = p.active.saturating_sub(1);
        }
        let gone = (self.view_count(id) == 0)
            .then(|| self.docs.remove(&id))
            .flatten();
        self.normalize();
        gone
    }
    /// Belgeyi tüm bölmelerden kaldırır.
    pub fn remove_doc(&mut self, id: DocId) -> Option<Document> {
        let mut gone = None;
        while let Some((p, t)) = self.locate(id) {
            gone = self.close_view(p, t);
        }
        gone
    }
    pub fn locate(&self, id: DocId) -> Option<(usize, usize)> {
        self.panes
            .iter()
            .enumerate()
            .find_map(|(i, p)| Some((i, p.position(id)?)))
    }
    /// Boş bölmeyi kaldırır; hiç sekme kalmadıysa yeni belge açar.
    pub fn normalize(&mut self) {
        if self.panes.len() > 1
            && let Some(i) = self.panes.iter().position(|p| p.tabs.is_empty())
        {
            self.panes.remove(i);
            self.focused = 0;
        }
        self.focused = self.focused.min(self.panes.len() - 1);
        for p in &mut self.panes {
            p.active = p.active.min(p.tabs.len().saturating_sub(1));
        }
        if self.panes[0].tabs.is_empty() {
            self.new_untitled();
        }
    }
    pub fn move_tab(&mut self, pane: usize, from: usize, to: usize) {
        let p = &mut self.panes[pane];
        if from >= p.tabs.len() || to >= p.tabs.len() || from == to {
            return;
        }
        let active = p.tabs[p.active].doc;
        let t = p.tabs.remove(from);
        p.tabs.insert(to, t);
        p.active = p.position(active).unwrap_or(0);
    }
    pub fn cycle(&mut self, forward: bool) {
        let p = &mut self.panes[self.focused];
        let n = p.tabs.len().max(1);
        p.active = (p.active + if forward { 1 } else { n - 1 }) % n;
    }
    /// Bölünmüşse birleştirir, değilse etkin belgeyi ikinci bölmede de açar.
    pub fn toggle_split(&mut self) {
        if self.panes.len() > 1 {
            let active = self.active_id();
            let other = self.panes.pop().unwrap_or_default();
            for t in other.tabs {
                if self.panes[0].position(t.doc).is_none() {
                    self.panes[0].tabs.push(t);
                }
            }
            self.focused = 0;
            if let Some(id) = active {
                self.focus(id);
            }
        } else if let Some(t) = self.active_tab() {
            // Süzgeç yalnızca kendi bölmesindedir.
            let mut view = t.view.clone();
            view.set_filter(None);
            let copy = Tab {
                doc: t.doc,
                view,
                goto: None,
                matches_seen: 0,
                marks: t.marks.clone(),
                filter: None,
                preview: Default::default(),
            };
            self.panes.push(Pane {
                tabs: vec![copy],
                active: 0,
            });
            self.focused = 1;
        }
    }
    /// `left` birinci, `right` ikinci bölmede etkin olur; odak soldadır.
    pub fn show_pair(&mut self, left: DocId, right: DocId) {
        if self.panes.len() == 1 {
            self.panes.push(Pane::default());
        }
        for (pane, id) in [(0, left), (1, right)] {
            if self.panes[pane].position(id).is_none()
                && let Some(i) = self.panes[1 - pane].position(id)
            {
                let src = &mut self.panes[1 - pane];
                let t = src.tabs.remove(i);
                if src.active > i {
                    src.active -= 1;
                }
                self.panes[pane].tabs.push(t);
            }
        }
        for (pane, id) in [(0, left), (1, right)] {
            let p = &mut self.panes[pane];
            p.active = p.position(id).unwrap_or(0);
        }
        self.focused = 0;
    }
    pub fn move_to_other(&mut self, pane: usize, index: usize) {
        if self.panes.len() == 1 {
            // Tek sekmeyi taşımak yalnızca boş bir bölme bırakırdı.
            if self.panes[0].tabs.len() < 2 {
                return;
            }
            self.panes.push(Pane::default());
        }
        let other = 1 - pane;
        if index >= self.panes[pane].tabs.len() {
            return;
        }
        let t = self.panes[pane].tabs.remove(index);
        let id = t.doc;
        let src = &mut self.panes[pane];
        if src.active > index {
            src.active -= 1;
        }
        if self.panes[other].position(id).is_none() {
            self.panes[other].tabs.push(t);
        }
        self.focused = other;
        self.normalize();
        self.focus(id);
    }
    /// `pane` içindeki görünüm belgeyi değiştirdi; diğer görünümler kaydırılır.
    pub fn rebase_others(&mut self, pane: usize, id: DocId, edits: &[EditSpan]) {
        for (i, p) in self.panes.iter_mut().enumerate() {
            if i != pane {
                for t in p.tabs.iter_mut().filter(|t| t.doc == id) {
                    t.view.rebase_spans(edits);
                }
            }
        }
    }
}

/// Yolları büyük/küçük harf ve ayraç farkı olmadan karşılaştırmak için.
pub fn path_key(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    if !cfg!(windows) {
        return s.into_owned();
    }
    let s = s.replace('/', "\\");
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_lowercase()
}

pub fn eol_name(e: Eol) -> &'static str {
    match e {
        Eol::Lf => "LF",
        Eol::CrLf => "CRLF",
        Eol::Cr => "CR",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(d: &mut Document, text: &str) {
        let end = d.buffer.snapshot().len();
        let e = rp_text::Edit {
            range: end..end,
            insert: text.into(),
        };
        d.buffer.edit(&[e], &[], &[], false).unwrap();
    }
    const STAMP: FileStamp = FileStamp {
        len: 1,
        modified: None,
    };

    #[test]
    fn edits_during_save_stay_dirty() {
        let mut d = Document::new(1);
        type_text(&mut d, "a");
        let s = d.begin_save("x.txt".into()).unwrap();
        type_text(&mut d, "b");
        assert_eq!(s.read(0..9), b"a");
        assert!(d.finish_save(STAMP).is_none());
        assert!(d.is_dirty() && d.path.is_some());
        // İkinci istek süren kaydı bekler, sonra yeniden kaydetmek gerekir.
        assert!(d.begin_save("x.txt".into()).is_some());
        type_text(&mut d, "c");
        assert!(d.begin_save("x.txt".into()).is_none());
        assert_eq!(d.finish_save(STAMP), Some("x.txt".into()));
        assert!(d.begin_save("x.txt".into()).is_some());
        assert!(d.finish_save(STAMP).is_none());
        assert!(!d.is_dirty());
        // Kayıt sürerken "farklı kaydet": içerik temiz olsa da yeni yola yazılır.
        assert!(d.begin_save("x.txt".into()).is_some());
        assert!(d.begin_save("y.txt".into()).is_none());
        assert_eq!(d.finish_save(STAMP), Some("y.txt".into()));
    }

    #[test]
    fn failed_save_keeps_dirty_and_open() {
        let mut d = Document::new(1);
        type_text(&mut d, "a");
        d.close_after_save = true;
        d.begin_save("x".into()).unwrap();
        d.fail_save();
        assert!(d.is_dirty() && !d.close_after_save && d.path.is_none());
    }

    #[test]
    fn format_change_is_dirty_until_saved() {
        let mut d = Document::new(1);
        d.format.bom = true;
        assert!(d.is_dirty());
        d.begin_save("x".into()).unwrap();
        // Kayıt sürerken biçim yeniden değişti.
        d.format.eol = Eol::Cr;
        d.finish_save(STAMP);
        assert!(d.is_dirty());
        d.format.eol = d.saved_format.eol;
        assert!(!d.is_dirty());
    }

    #[test]
    fn force_dirty_survives_undo() {
        let mut d = Document::new(1);
        d.force_dirty();
        type_text(&mut d, "a");
        d.buffer.undo();
        assert!(d.is_dirty());
    }

    fn names(w: &Workspace, pane: usize) -> Vec<u32> {
        w.panes[pane]
            .tabs
            .iter()
            .map(|t| w.docs[&t.doc].untitled)
            .collect()
    }

    #[test]
    fn close_reorder_and_numbering() {
        let mut w = Workspace::default();
        w.new_untitled();
        w.new_untitled();
        assert_eq!(names(&w, 0), [1, 2, 3]);
        w.move_tab(0, 2, 0);
        assert_eq!((names(&w, 0), w.panes[0].active), (vec![3, 1, 2], 0));
        w.close_view(0, 1);
        assert_eq!((names(&w, 0), w.panes[0].active), (vec![3, 2], 0));
        w.cycle(false);
        assert_eq!(w.panes[0].active, 1);
        w.new_untitled();
        assert_eq!(names(&w, 0), [3, 2, 1]);
        for _ in 0..3 {
            w.close_view(0, 0);
        }
        assert_eq!((names(&w, 0), w.docs.len()), (vec![1], 1));
    }

    #[test]
    fn split_shares_document_and_collapses() {
        let mut w = Workspace::default();
        let id = w.active_id().unwrap();
        w.toggle_split();
        assert_eq!((w.panes.len(), w.view_count(id), w.docs.len()), (2, 2, 1));
        assert!(w.close_view(1, 0).is_none());
        assert_eq!((w.panes.len(), w.focused), (1, 0));
        w.move_to_other(0, 0);
        assert_eq!(w.panes.len(), 1);
        let second = w.new_untitled();
        w.move_to_other(0, 1);
        assert_eq!((w.panes.len(), w.active_id()), (2, Some(second)));
        w.toggle_split();
        assert_eq!((w.panes.len(), w.active_id()), (1, Some(second)));
        assert_eq!(w.panes[0].tabs.len(), 2);
    }

    #[test]
    fn goto_line_column_and_range() {
        let mut d = Document::new(1);
        type_text(&mut d, "bir\niki\nüç\n");
        let mut t = Tab::new(d.id);
        let mut go = |g| {
            t.goto = Some(g);
            t.resolve_goto(&d, 4);
            t.view.primary().range()
        };
        assert_eq!(go(Goto::Line(1, 2)), 6..6);
        assert_eq!(go(Goto::Line(2, 1)), 8..8); // "ü" bölünmez
        assert_eq!(go(Goto::Line(999, 0)), 13..13);
        assert_eq!(go(Goto::Range(4..7, 1)), 4..7);
        assert_eq!(go(Goto::Range(4..7, 2)), 8..8); // içerik kaymış
    }

    #[cfg(windows)]
    #[test]
    fn same_path_different_spelling() {
        assert_eq!(
            path_key(Path::new(r"C:\A\b.TXT")),
            path_key(Path::new("c:/a/B.txt"))
        );
        assert_eq!(path_key(Path::new(r"\\?\C:\a")), path_key(Path::new(r"C:\A")));
    }
}
