//! Belgelerin yaşam döngüsü: açma, kaydetme, kapatma, oturum yedeği ve çıkış.
use crate::app::{App, parent_dir};
use crate::documents::{BackupRef, DiskAlert, DocId, Document, Goto, IfMissing, Marks, Pane, Tab, path_key};
use crate::files::{self, DialogRequest, Expect, Opened, SaveOutcome};
use crate::folder_replace::What;
use crate::i18n::{T, fill};
use crate::jobs::{DialogResult, Fault, Msg};
use crate::prompts::{Answer, Prompt};
use crate::session::{BackupJob, Content, DocEntry, MAX_BACKUP, Manifest, PaneEntry, Session, TabEntry};
use eframe::Frame;
use egui::{Context, ViewportCommand};
use rp_syntax::Highlighter;
use rp_text::{Buffer, Encoding, Selection};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BACKUP_DELAY: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quit {
    No,
    /// Çıkış istendi; kayıtlar ve sorular bekleniyor.
    Pending,
    /// Son oturum yazılıyor.
    Finishing,
    /// Pencere kapanabilir.
    Done,
}

pub struct Backup {
    session: Option<Arc<Mutex<Session>>>,
    dir: PathBuf,
    /// Sonraki denetim zamanı; değişiklik yoksa `None`.
    due: Option<Instant>,
    running: bool,
    /// Diske son yazılan ve yazılmakta olan bildirimler.
    last: Manifest,
    pending: Option<(Manifest, Vec<(DocId, BackupRef)>)>,
    /// Slotta duran, son bildirimde (ya da geri yüklenen oturumda) geçen dosyalar. Yalnızca bunlara
    /// yeniden başvurulabilir; diğerleri silinmiştir.
    kept: HashSet<String>,
    /// Okunamayan yedekler; dosyaları silinmesin diye bildirimde kalır.
    unread: Vec<DocEntry>,
    /// Bu açılışta yedeği okunan belgeler.
    restored: Vec<DocEntry>,
    /// Kullanıcının çıkarken atmayı seçtiği belgeler.
    discard: HashSet<DocId>,
    seq: u64,
}

impl Backup {
    pub fn new(session: Option<Session>) -> Self {
        Self {
            dir: session
                .as_ref()
                .map(|s| s.dir().to_path_buf())
                .unwrap_or_default(),
            session: session.map(|s| Arc::new(Mutex::new(s))),
            due: None,
            running: false,
            last: Manifest::default(),
            pending: None,
            kept: HashSet::new(),
            unread: vec![],
            restored: vec![],
            discard: HashSet::new(),
            // Çöküp yeniden açılan örnekler aynı dosya adını üretmesin.
            seq: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64),
        }
    }
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    /// Açılmayan belgenin yedeği varsa bildirimde kalır ve silinmez.
    pub fn keep_unread(&mut self, id: DocId) {
        let entry = self.restored.iter().find(|e| e.uid == id.0);
        self.unread.extend(entry.filter(|e| e.backup.is_some()).cloned());
    }
    /// Oturumu etkileyebilecek bir şey oldu.
    pub fn touch(&mut self) {
        self.due.get_or_insert_with(|| Instant::now() + BACKUP_DELAY);
    }
    #[cfg(test)]
    pub fn touch_now(&mut self) {
        self.due = Some(Instant::now());
    }
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        !self.running && self.due.is_none()
    }
}

impl App {
    /// Her karede: kuyruklar, yedek ve çıkış ilerletilir.
    pub fn lifecycle(&mut self, ctx: &Context, frame: &Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && self.quit != Quit::Done {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.quit == Quit::No {
                self.quit = Quit::Pending;
                self.backup.discard.clear();
                // Parola bekleyen belgeler oturumda kalır; çıkışı durdurmasınlar.
                self.prompts.retain(|p| !p.wants_password());
            }
            // Aynı karede gelen son tuşlar henüz belgeye işlenmedi; bir kare beklenir.
            ctx.request_repaint();
            self.pump_queues(frame);
            return;
        }
        self.pump_queues(frame);
        if self.quit == Quit::Pending && self.is_settled() {
            self.try_finish();
        }
        if self.quit == Quit::Done {
            self.leave_for_update();
            self.save_state();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.pump_backup(ctx);
    }

    pub fn is_settled(&self) -> bool {
        self.prompts.is_empty()
            // Bu karenin tuşları belgeye çizim sırasında işlenir.
            && !self.input_busy
            && !self.dialog_open
            && self.save_queue.is_empty()
            && !self.op_running
            && self.sealing.running == 0
            // Yoldaki yer imleri oturuma yazılmalı.
            && self.relocations.is_empty()
            // Okunmakta olan yedek henüz kirli sayılmaz; beklenmezse silinebilir.
            && self
                .ws
                .docs
                .values()
                .all(|d| d.saving.is_none() && (d.locked || !(d.loading && d.backup.is_some())))
    }

    fn pump_queues(&mut self, frame: &Frame) {
        while let Some(&id) = self.save_queue.front() {
            let Some(d) = self.ws.docs.get(&id).filter(|d| d.is_dirty()) else {
                self.save_queue.pop_front();
                continue;
            };
            // Adsız belgeler sırayla sorulur.
            if d.path.is_none() {
                if self.dialog_open {
                    break;
                }
                self.ws.focus(id);
                self.scroll_to_tab = true;
            }
            self.save_queue.pop_front();
            self.save_doc(id, frame);
        }
        while self.prompts.is_empty()
            && !self.dialog_open
            && let Some(id) = self.close_queue.pop_front()
        {
            if self.ws.docs.contains_key(&id) {
                self.close_doc(id);
            }
        }
    }

    // --- Açma ---

    pub fn open_path(&mut self, path: PathBuf, goto: Option<Goto>) {
        self.open_with(path, goto, IfMissing::Error);
    }

    pub fn reopen_closed(&mut self) {
        while let Some(p) = self.closed.pop() {
            if self.ws.find_path(&p).is_none() {
                self.open_with(p, None, IfMissing::Skip);
                break;
            }
        }
    }

    pub fn open_with(&mut self, path: PathBuf, goto: Option<Goto>, if_missing: IfMissing) {
        if let Some(id) = self.ws.find_path(&path) {
            self.ws.focus(id);
            if let Some((tab, _)) = self.ws.active_mut()
                && goto.is_some()
            {
                tab.goto = goto;
            }
            self.show_active();
            return;
        }
        let mut d = Document::new(0);
        d.path = Some(path.clone());
        d.loading = true;
        d.opened = false;
        d.if_missing = if_missing;
        files::load(&self.jobs, &d, path, None, None, self.passwords(None));
        self.add_replacing_pristine(d);
        if let Some((tab, _)) = self.ws.active_mut() {
            tab.goto = goto;
        }
    }

    /// Dokunulmamış boş sekmenin yerine geçer.
    pub fn add_replacing_pristine(&mut self, d: Document) {
        let pristine = self.ws.active_doc().filter(|d| d.is_pristine()).map(|d| d.id);
        let id = self.ws.add(d);
        if let Some(p) = pristine {
            self.ws.remove_doc(p);
            self.ws.focus(id);
        }
        self.show_active();
    }

    pub fn on_loaded(&mut self, id: DocId, generation: u32, result: Result<Opened, Fault>) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        if d.generation != generation || !d.loading {
            return;
        }
        match result {
            Ok(Opened::Missing) if !d.opened && d.if_missing == IfMissing::Create => {
                d.loading = false;
                d.opened = true;
                (d.format, d.saved_format) = (self.ws.new_format, self.ws.new_format);
                d.reset_language();
            }
            Ok(Opened::Missing) => self.on_missing(id),
            Ok(Opened::Folder) => {
                let path = d.path.clone();
                if d.opened {
                    d.loading = false;
                } else {
                    self.ws.remove_doc(id);
                }
                if let Some(p) = path {
                    self.set_folder(p);
                }
            }
            Ok(Opened::File(file, canonical, secret)) => {
                let first = !d.opened;
                d.tried = false;
                if let Some(s) = &secret {
                    let p = s.passphrase.clone();
                    self.remember(&p);
                }
                // Kısa yol/bağlantı ile aynı dosya zaten açıksa ikinci kopya kapatılır.
                if first && let Some(c) = &canonical {
                    let twin =
                        self.ws.docs.values().find(|o| {
                            o.id != id && o.canonical.as_deref().map(path_key) == Some(path_key(c))
                        });
                    if let Some(twin) = twin.map(|t| t.id) {
                        let goto = self.ws.tabs_of(id).find_map(|t| t.goto.take());
                        let compared = self.compared_docs().filter(|d| d.contains(&id));
                        self.ws.remove_doc(id);
                        self.ws.focus(twin);
                        if let Some((tab, _)) = self.ws.active_mut()
                            && goto.is_some()
                        {
                            tab.goto = goto;
                        }
                        self.show_active();
                        if let Some(docs) = compared {
                            self.compare_twin(docs, id, twin);
                        }
                        return;
                    }
                }
                let Some(d) = self.ws.docs.get_mut(&id) else {
                    return;
                };
                let old = d.buffer.snapshot();
                d.secret = secret;
                d.replace_content(*file);
                d.canonical = canonical;
                d.backup = None;
                let lossy = d
                    .lossy
                    .then(|| crate::pick::encoding_name(d.format.encoding, d.format.bom));
                let name = d.file_name().unwrap_or_default();
                if self.find.bounds_doc == Some(id) {
                    // Eski içeriğin aralığı yenisinde anlamsızdır.
                    self.find.bounds = None;
                }
                if let Some(e) = lossy {
                    self.toasts.error(fill(self.lang.t(T::LossyOpened), &[&name, &e]));
                }
                if let (true, Some(p)) = (first, &d.path) {
                    self.state.add_recent(p);
                }
                if !first {
                    // Görünümler eski içeriğe ait durum taşır; imlecin satırı korunur.
                    let follow = self.ws.docs.get(&id).is_some_and(|d| d.follow);
                    for t in self.ws.tabs_of(id) {
                        let end = follow && t.view.at_end();
                        let filter = t.filter.take();
                        let head = t.view.primary().head;
                        let line = old.line_of(head);
                        let col = head - old.line_start(line).unwrap_or(head);
                        let lines = t.view.bookmarks().iter().map(|&b| old.line_of(b));
                        let marks = Marks::Lines(lines.collect());
                        *t = Tab::new(id);
                        t.marks = Some(marks);
                        t.filter = filter;
                        if end {
                            t.view.scroll_to_end();
                        } else {
                            t.goto = Some(Goto::Line(line, col));
                        }
                    }
                }
            }
            Err(Fault::Locked) => self.ask_password(id),
            Err(e) => {
                let name = d.path.clone().unwrap_or_default();
                if d.opened {
                    d.loading = false;
                } else {
                    self.ws.remove_doc(id);
                }
                let text = fill(
                    self.t(T::OpenFailed),
                    &[&name.to_string_lossy(), &e.text(self.lang)],
                );
                self.toasts.error(text);
            }
        }
    }

    /// Açılmak istenen dosya yok.
    fn on_missing(&mut self, id: DocId) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        let name = d.path.clone().unwrap_or_default().to_string_lossy().into_owned();
        let if_missing = d.if_missing;
        if d.opened {
            d.loading = false;
        } else {
            self.ws.remove_doc(id);
        }
        match if_missing {
            IfMissing::Skip => return self.reopen_closed(),
            IfMissing::Forget => self.state.recent.retain(|r| *r != name),
            IfMissing::Error | IfMissing::Create => {}
        }
        self.toasts.error(fill(self.t(T::FileMissing), &[&name]));
    }

    pub fn reload(&mut self, id: DocId, encoding: Option<Encoding>) {
        let secret = self.ws.docs.get(&id).and_then(|d| d.secret.clone());
        let known = self.passwords(secret.as_ref());
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        let Some(path) = d.path.clone() else { return };
        if d.loading || d.saving.is_some() {
            return;
        }
        d.tried = false;
        if encoding.is_some() {
            d.encoding_manual = encoding;
        }
        d.loading = true;
        files::load(&self.jobs, d, path, d.encoding_manual, None, known);
    }

    /// Dışarıda değişen dosya için pencere açar. Yalnızca görünen belge için sorulur; arka
    /// plandaki sekmeler gösterilince sıra onlara gelir.
    pub fn ask_changed(&mut self) {
        for d in self.ws.docs.values_mut().filter(|d| d.alert.is_none()) {
            d.asked = false;
        }
        let docs = &self.ws.docs;
        let changed = |id: &DocId| matches!(docs.get(id).and_then(|d| d.alert), Some(DiskAlert::Changed(_)));
        // Çıkışı bu soru bekletmez; değişiklik oturumla birlikte korunur.
        let quits = self.quit != Quit::No;
        self.prompts
            .retain(|p| !matches!(p, Prompt::Changed { doc } if quits || !changed(doc)));
        if self.has_modal() || self.settings_open || self.dialog_open || quits {
            return;
        }
        let Some(id) = self.ws.active_id().filter(|id| changed(id)) else {
            return;
        };
        let d = self.ws.docs.get_mut(&id).filter(|d| !d.asked && !d.loading);
        if let Some(d) = d {
            d.asked = true;
            self.prompts.push_back(Prompt::Changed { doc: id });
        }
    }

    // --- Kaydetme ---

    pub fn save_doc(&mut self, id: DocId, frame: &Frame) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        let Some(path) = d.path.clone() else {
            self.save_as(id, frame);
            return;
        };
        if d.lossy {
            self.ask_lossy(id, path);
            return;
        }
        // Takip edilen dosyaya başka bir program yazıyor; eski içeriği geri konmaz.
        if d.follow && !d.is_dirty() {
            return;
        }
        let expect = d.stamp.map_or(Expect::Missing, Expect::Stamp);
        self.save_tidy(id, path, expect);
    }

    /// Ayarlardaki düzeltmeleri yapıp yazmayı başlatır.
    fn save_tidy(&mut self, id: DocId, path: PathBuf, expect: Expect) {
        self.tidy(id, &path);
        if let Some(d) = self.ws.docs.get_mut(&id) {
            files::save(&self.jobs, d, path, expect);
        }
    }

    /// Dosyanın üzerine yazmak dokunulmamış baytları da değiştirecekse bir kez sorulur.
    fn ask_lossy(&mut self, id: DocId, path: PathBuf) {
        let asked = |p: &Prompt| matches!(p, Prompt::Lossy { doc, .. } if *doc == id);
        if !self.prompts.iter().any(asked) {
            self.prompts.push_back(Prompt::Lossy { doc: id, path });
        }
    }

    pub fn save_as(&mut self, id: DocId, frame: &Frame) {
        let Some(d) = self.ws.docs.get(&id).filter(|d| !d.loading) else {
            return;
        };
        let name = d
            .file_name()
            .unwrap_or_else(|| format!("{}.txt", self.doc_name(d)));
        let dir = parent_dir(d.path.as_deref()).or_else(|| self.tree.root.clone());
        self.dialog(DialogRequest::SaveAs { doc: id, dir, name }, frame);
    }

    /// Kayıt tamamlanamadı: ona bağlı kapatma ve çıkış da durur.
    fn abort_pending(&mut self, id: Option<DocId>) {
        if let Some(d) = id.and_then(|id| self.ws.docs.get_mut(&id)) {
            d.close_after_save = false;
        }
        self.save_queue.clear();
        self.close_queue.clear();
        self.quit = Quit::No;
        self.cancel_restart();
        // Çalışma sürüyor: atılması seçilen belgeler yeniden yedeklenmeli.
        self.backup.discard.clear();
        self.backup.touch();
    }

    pub fn on_saved(&mut self, id: DocId, outcome: SaveOutcome) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        let path = d.saving.as_ref().map(|s| s.path.clone()).unwrap_or_default();
        let close = d.close_after_save;
        if !matches!(outcome, SaveOutcome::Saved(_))
            && let Some(p) = d.fail_save()
        {
            // Kullanıcı bu sırada başka yere kaydetmeyi seçti; ilk yolun hatası onu durdurmaz.
            if let SaveOutcome::Failed(e) = outcome {
                self.save_failed(&path, &e);
            }
            if let Some(d) = self.ws.docs.get_mut(&id) {
                files::save(&self.jobs, d, p, Expect::Anything);
            }
            return;
        }
        if !matches!(outcome, SaveOutcome::Saved(_)) {
            self.run_after_save = self.run_after_save.filter(|r| *r != id);
        }
        match outcome {
            SaveOutcome::Saved(stamp) => {
                let again = d.finish_save(stamp);
                self.state.add_recent(&path);
                if let Some(p) = again {
                    // Farklı yol kullanıcı tarafından kaydetme penceresinde onaylandı.
                    let expect = if d.path.as_ref() == Some(&p) {
                        Expect::Stamp(stamp)
                    } else {
                        Expect::Anything
                    };
                    files::save(&self.jobs, d, p, expect);
                } else {
                    d.close_after_save = false;
                    self.scm.refresh();
                    self.run_saved(id);
                    // Kayıt sürerken yazıldıysa yeniden sorulur.
                    if close {
                        self.close_doc(id);
                    }
                }
            }
            SaveOutcome::Conflict => {
                // Aynı değişiklik için ayrıca "yenilensin mi" sorulmaz; vazgeçilirse uyarı satırı kalır.
                let own = self
                    .ws
                    .docs
                    .get_mut(&id)
                    .filter(|d| d.path.as_ref() == Some(&path));
                if let Some(d) = own
                    && let Ok(now) = rp_text::FileStamp::of(&path)
                {
                    d.alert = Some(DiskAlert::Changed(now));
                    d.asked = true;
                    self.prompts
                        .retain(|p| !matches!(p, Prompt::Changed { doc } if *doc == id));
                }
                self.prompts.push_back(Prompt::Conflict { doc: id, path, close });
            }
            SaveOutcome::Unencodable(encoding) => {
                self.prompts.push_back(Prompt::Unencodable {
                    doc: id,
                    path,
                    encoding,
                    close,
                });
            }
            SaveOutcome::Failed(e) => {
                self.abort_pending(Some(id));
                self.save_failed(&path, &e);
            }
        }
    }

    fn save_failed(&mut self, path: &std::path::Path, e: &Fault) {
        let e = e.text(self.lang);
        let text = fill(self.t(T::SaveFailed), &[&path.to_string_lossy(), &e]);
        self.toasts.error(text);
    }

    pub fn on_dialog(&mut self, r: DialogResult, frame: &Frame) {
        self.dialog_open = false;
        self.focus_editor = true;
        match r {
            DialogResult::Open(paths) => {
                for p in paths {
                    self.open_path(p, None);
                }
            }
            DialogResult::Folder(p) => {
                if let Some(p) = p {
                    self.set_folder(p);
                }
            }
            DialogResult::SearchFolder(p) => {
                if let Some(p) = p {
                    self.folder.root = Some(p);
                    self.folder.typed();
                }
            }
            DialogResult::Compare(doc, p) => {
                if let Some(p) = p {
                    self.compare_with_file(doc, p);
                }
            }
            DialogResult::Quick(paths, folder) => self.add_quick(&paths, folder),
            DialogResult::SaveAs(id, None) => self.abort_pending(Some(id)),
            DialogResult::SaveAs(id, Some(path)) => {
                let other = self.ws.find_path(&path).filter(|o| *o != id);
                if other.is_some() {
                    self.abort_pending(Some(id));
                    self.toasts
                        .error(fill(self.lang.t(T::AlreadyOpen), &[&path.to_string_lossy()]));
                } else if let Some(d) = self.ws.docs.get_mut(&id) {
                    // Aynı dosyanın üzerine yazmak, kayıp konusunda uyarılmayı gerektirir.
                    let same = d.path.as_deref().is_some_and(|p| path_key(p) == path_key(&path));
                    if d.lossy && same {
                        self.ask_lossy(id, path);
                    } else {
                        self.save_tidy(id, path, Expect::Anything);
                    }
                }
            }
        }
        self.pump_queues(frame);
    }

    // --- Kapatma ---

    /// Bir sekmeyi kapatır. Belge başka bölmede de açıksa sormaya gerek yoktur.
    pub fn request_close(&mut self, pane: usize, index: usize) {
        let Some(id) = self
            .ws
            .panes
            .get(pane)
            .and_then(|p| p.tabs.get(index))
            .map(|t| t.doc)
        else {
            return;
        };
        if self.ws.view_count(id) > 1 {
            self.ws.close_view(pane, index);
            self.show_active();
        } else {
            self.close_doc(id);
        }
    }

    fn close_doc(&mut self, id: DocId) {
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        if d.saving.is_some() {
            d.close_after_save = true;
        } else if d.is_dirty() {
            self.ws.focus(id);
            self.scroll_to_tab = true;
            self.prompts.push_back(Prompt::Close { doc: id });
        } else if !(d.loading && d.backup.is_some()) {
            // Yedeği henüz okunmamış belge kapatılamaz; içeriği kaybolurdu.
            self.remove(id);
        }
    }

    fn remove(&mut self, id: DocId) {
        if let Some(d) = self.ws.remove_doc(id) {
            self.closed.extend(d.path);
        }
        self.show_active();
        self.backup.touch();
    }

    pub fn answer(&mut self, p: Prompt, a: Answer, ctx: &Context, frame: &Frame) {
        self.focus_editor = true;
        let set_close = |app: &mut Self, id: &DocId, close: bool| {
            if let Some(d) = app.ws.docs.get_mut(id) {
                d.close_after_save = close;
            }
        };
        match (p, a) {
            (Prompt::Reload { doc, encoding }, Answer::Primary) => self.reload(doc, encoding),
            (Prompt::Reload { .. }, _) => {}
            (Prompt::Changed { doc }, Answer::Primary) => self.reload(doc, None),
            (Prompt::Changed { doc }, Answer::Secondary) => self.keep_mine(doc),
            // Karar sonraya kalır; editörün üstündeki uyarı durur.
            (Prompt::Changed { .. }, Answer::Cancel) => {}
            (Prompt::ReplaceInFolder, Answer::Primary) => self.replace_in_folder(What::All),
            (Prompt::ReplaceInFolder, _) => {}
            (Prompt::GitDiscard { act, .. }, Answer::Primary) => self.git_act(act),
            (Prompt::GitDiscard { .. }, _) => {}
            (Prompt::GitAbort { ongoing }, Answer::Primary) => self.git_act(crate::scm::Act::Abort(ongoing)),
            (Prompt::GitAbort { .. }, _) => {}
            (
                Prompt::Close { doc }
                | Prompt::Conflict { doc, .. }
                | Prompt::Unencodable { doc, .. }
                | Prompt::Lossy { doc, .. },
                Answer::Cancel,
            ) => {
                self.abort_pending(Some(doc));
            }
            (Prompt::Quit { .. } | Prompt::BackupFailed { .. }, Answer::Cancel) => self.abort_pending(None),
            (Prompt::Close { doc }, Answer::Primary) => {
                set_close(self, &doc, true);
                self.save_doc(doc, frame);
            }
            (Prompt::Close { doc }, Answer::Secondary) => self.remove(doc),
            (Prompt::Quit { docs }, Answer::Primary) => self.save_queue.extend(docs),
            (Prompt::Quit { docs }, Answer::Secondary) => self.backup.discard.extend(docs),
            (Prompt::Lossy { doc, .. }, Answer::Primary) => {
                if let Some(d) = self.ws.docs.get_mut(&doc) {
                    d.lossy = false;
                }
                self.save_doc(doc, frame);
            }
            (Prompt::Lossy { doc, .. }, Answer::Secondary) => self.save_as(doc, frame),
            (Prompt::Conflict { doc, path, close }, Answer::Primary) => {
                set_close(self, &doc, close);
                if let Some(d) = self.ws.docs.get_mut(&doc) {
                    files::save(&self.jobs, d, path, Expect::Anything);
                }
            }
            (Prompt::Conflict { doc, close, .. }, Answer::Secondary) => {
                set_close(self, &doc, close);
                self.save_as(doc, frame);
            }
            (Prompt::Unencodable { doc, path, close, .. }, _) => {
                set_close(self, &doc, close);
                if let Some(d) = self.ws.docs.get_mut(&doc) {
                    d.format.encoding = encoding_rs::UTF_8;
                    // Yeni yolsa pencere onayladı; aynı yolsa damga denetlenir.
                    let expect = if d.path.as_ref() == Some(&path) {
                        d.stamp.map_or(Expect::Missing, Expect::Stamp)
                    } else {
                        Expect::Anything
                    };
                    files::save(&self.jobs, d, path, expect);
                }
            }
            (Prompt::Unlock { doc, .. }, Answer::Primary) => {
                let p = self.take_password();
                self.unlock(doc, p);
            }
            (Prompt::Unlock { doc, .. }, _) => self.cancel_unlock(doc),
            (Prompt::Seal { path }, Answer::Primary) => {
                let p = self.take_password();
                self.start_seal(path, Some(p), true);
            }
            (Prompt::Unseal { path, .. }, Answer::Primary) => {
                let p = self.take_password();
                self.start_seal(path, Some(p), false);
            }
            (Prompt::Seal { .. } | Prompt::Unseal { .. }, _) => drop(self.take_password()),
            (Prompt::RemoveFolder { id, .. }, Answer::Primary) => {
                let r = self.quick.remove(id);
                self.quick_done(r);
            }
            (Prompt::RemoveFolder { .. }, _) => {}
            (Prompt::BackupFailed { .. }, _) => {
                self.quit = Quit::Done;
                ctx.request_repaint();
            }
        }
    }

    // --- Çıkış ---

    /// Çıkışta yedeklenmeyecek, bu yüzden sorulması gereken belgeler.
    fn unprotected(&self) -> Vec<DocId> {
        let keep = self.settings.restore_session && self.backup.session.is_some();
        self.ws
            .docs
            .values()
            .filter(|d| d.is_dirty() && !self.backup.discard.contains(&d.id))
            .filter(|d| !keep || d.buffer.snapshot().len() > MAX_BACKUP)
            .map(|d| d.id)
            .collect()
    }

    fn try_finish(&mut self) {
        let docs = self.unprotected();
        if !docs.is_empty() {
            self.prompts.push_back(Prompt::Quit { docs });
        } else if self.backup.session.is_none() {
            self.quit = Quit::Done;
        } else if !self.backup.running {
            self.quit = Quit::Finishing;
            if !self.write_backup() {
                self.quit = Quit::Done;
            }
        }
    }

    // --- Oturum ---

    fn pump_backup(&mut self, ctx: &Context) {
        if self.quit == Quit::Finishing || self.quit == Quit::Done {
            return;
        }
        let Some(due) = self.backup.due else { return };
        let now = Instant::now();
        if now < due || self.backup.running {
            // Yazma bitince ileti zaten uyandırır.
            if !self.backup.running {
                ctx.request_repaint_after(due - now);
            }
            return;
        }
        self.backup.due = None;
        self.write_backup();
    }

    /// Değişiklik varsa yedeği arka planda yazar; yazılacak bir şey yoksa `false`.
    fn write_backup(&mut self) -> bool {
        let Some(session) = self.backup.session.clone() else {
            return false;
        };
        let (manifest, contents, refs) = self.manifest();
        if contents.is_empty() && manifest == self.backup.last {
            return false;
        }
        self.backup.running = true;
        self.backup.pending = Some((manifest.clone(), refs));
        let job = BackupJob { contents, manifest };
        self.jobs.spawn(
            move |_| {
                let mut s = session.lock().unwrap_or_else(|e| e.into_inner());
                Msg::Backup(s.write(&job).map_err(Fault::from))
            },
            || Msg::Backup(Err(Fault::Panic)),
        );
        true
    }

    pub fn on_backup(&mut self, r: Result<(), Fault>) {
        self.backup.running = false;
        let pending = self.backup.pending.take();
        match (r, pending) {
            (Ok(()), Some((manifest, refs))) => {
                let docs = manifest.docs.iter();
                self.backup.kept = docs.filter_map(|d| d.backup.clone()).collect();
                self.backup.last = manifest;
                // Bildirimde yedeği geçmeyen belgenin dosyası az önce silindi. Belge aynı sürümde
                // yeniden kirlenebilir (geri alma, dosyanın silinmesi); ölü dosyaya başvurmasın.
                for d in self.ws.docs.values_mut() {
                    d.backup = d.backup.take().filter(|b| self.backup.kept.contains(&b.file));
                }
                for (id, b) in refs {
                    if let Some(d) = self.ws.docs.get_mut(&id) {
                        d.backup = Some(b);
                    }
                }
                // Yazma sürerken değişiklik olduysa `lifecycle` bir tur daha yazar, yoksa bitirir.
                if self.quit == Quit::Finishing {
                    self.quit = Quit::Pending;
                }
            }
            (Err(e), _) => {
                let e = e.text(self.lang);
                if self.quit == Quit::Finishing {
                    self.quit = Quit::Pending;
                    self.prompts.push_back(Prompt::BackupFailed { error: e });
                } else {
                    self.toasts.error(fill(self.lang.t(T::BackupFailed), &[&e]));
                }
            }
            (Ok(()), None) => {}
        }
    }

    fn manifest(&mut self) -> (Manifest, Vec<Content>, Vec<(DocId, BackupRef)>) {
        let (mut contents, mut refs) = (vec![], vec![]);
        if self.quit == Quit::Finishing && !self.settings.restore_session {
            // Açılışta okunamayan ve parolası yazılmayan yedekler sonraki açılışta kurtarılsın.
            let locked = |e: &&DocEntry| self.ws.docs.get(&DocId(e.uid)).is_some_and(|d| d.locked);
            let locked = self.backup.restored.iter().filter(locked);
            let manifest = Manifest {
                docs: self.backup.unread.iter().chain(locked).cloned().collect(),
                ..Default::default()
            };
            return (manifest, contents, refs);
        }
        let mut docs = vec![];
        for d in self.ws.docs.values() {
            let s = d.buffer.snapshot();
            let keep = d.is_dirty() && s.len() <= MAX_BACKUP && !self.backup.discard.contains(&d.id);
            let backup = if d.loading {
                // Geri yüklenmekte olan içerik okunana dek eski yedeği korunur.
                d.backup.as_ref().map(|b| b.file.clone())
            } else if !keep {
                None
            } else if let Some(b) = d
                .backup
                .as_ref()
                .filter(|b| (b.generation, b.revision) == (d.generation, s.revision()))
                .filter(|b| self.backup.kept.contains(&b.file) && self.backup.dir.join(&b.file).is_file())
            {
                Some(b.file.clone())
            } else {
                self.backup.seq += 1;
                let file = format!("{:016x}-{:x}.bak", d.id.0, self.backup.seq);
                refs.push((
                    d.id,
                    BackupRef {
                        file: file.clone(),
                        generation: d.generation,
                        revision: s.revision(),
                    },
                ));
                contents.push((file.clone(), s, d.secret.clone()));
                Some(file)
            };
            if backup.is_none() && d.path.is_none() {
                continue;
            }
            docs.push(DocEntry {
                uid: d.id.0,
                path: d.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                untitled: d.untitled,
                sealed: backup.is_some() && self.is_sealed_doc(d),
                backup,
                format: d.format.into(),
                saved_format: d.saved_format.into(),
                stamp: d.stamp.map(Into::into),
                lossy: d.lossy,
                language: d.language_manual.then(|| d.hl.language().name.to_owned()),
            });
        }
        docs.extend(self.backup.unread.iter().cloned());
        let ids: HashSet<u64> = docs.iter().map(|d| d.uid).collect();
        let panes = self
            .ws
            .panes
            .iter()
            .map(|p| {
                let mut entry = PaneEntry::default();
                for (i, t) in p.tabs.iter().enumerate().filter(|(_, t)| ids.contains(&t.doc.0)) {
                    if i == p.active {
                        entry.active = entry.tabs.len();
                    }
                    let sel = match &t.goto {
                        Some(Goto::Select(s)) => *s,
                        _ => t.view.primary(),
                    };
                    entry.tabs.push(TabEntry {
                        doc: t.doc.0,
                        anchor: sel.anchor,
                        head: sel.head,
                        bookmarks: match &t.marks {
                            Some(Marks::Bytes(b)) => b.clone(),
                            _ => t.view.bookmarks().to_vec(),
                        },
                    });
                }
                entry
            })
            .collect();
        let manifest = Manifest {
            docs,
            panes,
            focused: self.ws.focused,
            ratio: self.ws.ratio,
            folder: self.tree.root.as_ref().map(|r| r.to_string_lossy().into_owned()),
        };
        (manifest, contents, refs)
    }

    pub fn restore_session(&mut self, m: Manifest) {
        if let Some(f) = &m.folder {
            let shown = (self.settings.sidebar, self.settings.sidebar_view);
            self.set_folder(f.into());
            (self.settings.sidebar, self.settings.sidebar_view) = shown;
        }
        // Ayar kapalı olsa da çökmeden kalan kaydedilmemiş içerik geri yüklenir.
        let docs: Vec<&DocEntry> = m
            .docs
            .iter()
            .filter(|e| e.backup.is_some() || (self.settings.restore_session && e.path.is_some()))
            .collect();
        if docs.is_empty() {
            return;
        }
        self.ws.docs.clear();
        self.ws.panes = vec![Pane::default()];
        for e in docs {
            let mut d = Document::new(e.untitled);
            d.id = DocId(e.uid);
            d.path = e.path.as_ref().map(PathBuf::from);
            d.format = e.format.to_format();
            d.saved_format = e.saved_format.to_format();
            d.stamp = e.stamp.map(|s| s.to_stamp());
            d.lossy = e.lossy;
            d.loading = true;
            d.opened = false;
            if let Some(l) = e
                .language
                .as_ref()
                .and_then(|n| rp_syntax::languages().iter().find(|l| l.name == *n))
            {
                d.language_manual = true;
                d.hl = Highlighter::new(*l);
            }
            if let Some(b) = &e.backup {
                self.backup.kept.insert(b.clone());
                self.backup.restored.push(e.clone());
                d.backup = Some(BackupRef {
                    file: b.clone(),
                    generation: u32::MAX,
                    revision: 0,
                });
                let known = self.passwords(None);
                files::restore(&self.jobs, d.id, self.backup.file(b), e.sealed, known);
            } else if let Some(p) = d.path.clone() {
                // Dosya değişmediyse önceki kodlama (elle seçilmiş olabilir) geçerlidir.
                let encoding = d.stamp.map(|s| (d.format.encoding, s));
                files::load(&self.jobs, &d, p, None, encoding, self.passwords(None));
            }
            self.ws.docs.insert(d.id, d);
        }
        for (i, p) in m.panes.iter().take(2).enumerate() {
            let mut pane = Pane::default();
            for (n, t) in p.tabs.iter().enumerate() {
                let id = DocId(t.doc);
                if !self.ws.docs.contains_key(&id) || pane.tabs.iter().any(|x| x.doc == id) {
                    continue;
                }
                if n == p.active {
                    pane.active = pane.tabs.len();
                }
                let mut tab = Tab::new(id);
                tab.goto = Some(Goto::Select(Selection {
                    anchor: t.anchor,
                    head: t.head,
                }));
                tab.marks = Some(Marks::Bytes(t.bookmarks.clone()));
                pane.tabs.push(tab);
            }
            if i == 0 {
                self.ws.panes[0] = pane;
            } else {
                self.ws.panes.push(pane);
            }
        }
        // Hiçbir bölmede görünmeyen belge de kaybolmasın.
        let orphans: Vec<DocId> = self
            .ws
            .docs
            .keys()
            .copied()
            .filter(|id| self.ws.view_count(*id) == 0)
            .collect();
        self.ws.panes[0].tabs.extend(orphans.into_iter().map(Tab::new));
        self.ws.focused = m.focused;
        if (0.1..=0.9).contains(&m.ratio) {
            self.ws.ratio = m.ratio;
        }
        self.ws.normalize();
        // Devralınan slotlar ancak ilk yazmadan sonra boşalır.
        self.backup.due = Some(Instant::now());
    }

    /// Yüklenmekte olan belgenin yedeği, oturumdan geldiği gibidir.
    fn is_sealed_doc(&self, d: &Document) -> bool {
        let restored = self.backup.restored.iter().find(|e| e.uid == d.id.0);
        if d.loading {
            restored.is_some_and(|e| e.sealed)
        } else {
            d.secret.is_some()
        }
    }

    pub fn on_restored(
        &mut self,
        id: DocId,
        result: Result<(Vec<u8>, Option<Arc<crate::vault::Secret>>), Fault>,
    ) {
        if let Ok((_, Some(s))) = &result {
            self.remember(&s.passphrase);
        }
        let Some(d) = self.ws.docs.get_mut(&id) else {
            return;
        };
        match result {
            Err(Fault::Locked) => self.ask_password(id),
            Ok((bytes, secret)) => {
                d.secret = secret;
                d.tried = false;
                d.buffer = Buffer::from_bytes(bytes);
                d.force_dirty();
                d.generation += 1;
                d.loading = false;
                d.opened = true;
                d.reset_language();
                let (generation, revision) = (d.generation, d.buffer.snapshot().revision());
                if let Some(b) = &mut d.backup {
                    b.generation = generation;
                    b.revision = revision;
                }
            }
            Err(e) => {
                // Dosya temizlikte silinmesin diye başka uzantıyla saklanır.
                let file = d.backup.as_ref().map(|b| self.backup.dir.join(&b.file));
                let file = file.unwrap_or_default();
                let kept = file.with_extension("bak-failed");
                let shown = if std::fs::rename(&file, &kept).is_ok() {
                    kept
                } else {
                    // Kilitli olabilir: bildirimde kalır, sonraki açılışta yeniden denenir.
                    let mut entries = self.backup.restored.iter();
                    if let Some(e) = entries.find(|e| e.uid == id.0).filter(|_| file.exists()) {
                        self.backup.unread.push(e.clone());
                    }
                    file
                };
                self.ws.remove_doc(id);
                self.toasts.error(fill(
                    self.lang.t(T::OpenFailed),
                    &[&shown.to_string_lossy(), &e.text(self.lang)],
                ));
            }
        }
    }
}
