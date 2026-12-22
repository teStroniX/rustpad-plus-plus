//! Arka plan işleri ve arayüze dönen iletiler.
use crate::documents::{DocId, DocKey};
use crate::files::SaveOutcome;
use crate::folder_search::FolderMsg;
use crate::search::SearchMsg;
use crate::sidebar::DirMsg;
use rp_ops::{Change, OpError};
use rp_text::{Eol, FileStamp, LoadedFile};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Msg {
    Loaded {
        doc: DocId,
        generation: u32,
        result: Result<(LoadedFile, Option<PathBuf>), String>,
    },
    /// Oturumdan geri yüklenen kaydedilmemiş içerik.
    Restored {
        doc: DocId,
        result: Result<Vec<u8>, String>,
    },
    Saved {
        doc: DocId,
        outcome: SaveOutcome,
    },
    /// Diskteki hali değişen belgeler; `None` dosya silinmiş demektir.
    Disk(Vec<(DocId, FileStamp, Option<FileStamp>)>),
    Dialog(DialogResult),
    Op {
        key: DocKey,
        /// Hata `None` ise iş çöktü.
        result: Result<Change, Option<OpError>>,
        /// Satır sonu dönüşümüyse yeni biçim.
        eol: Option<Eol>,
    },
    Search(SearchMsg),
    Folder(FolderMsg),
    Dir(DirMsg),
    Backup(Result<(), String>),
}

pub enum DialogResult {
    Open(Vec<PathBuf>),
    Folder(Option<PathBuf>),
    SearchFolder(Option<PathBuf>),
    SaveAs(DocId, Option<PathBuf>),
}

#[derive(Clone)]
pub struct Jobs {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Jobs {
    pub fn new(ctx: egui::Context) -> (Self, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Self { tx, ctx }, rx)
    }
    pub fn send(&self, msg: Msg) {
        if self.tx.send(msg).is_ok() {
            self.ctx.request_repaint();
        }
    }
    /// İş çökerse arayüz sonsuza dek beklemesin diye `on_panic` iletisi gider.
    pub fn spawn(
        &self,
        work: impl FnOnce(&Jobs) -> Msg + Send + 'static,
        on_panic: impl FnOnce() -> Msg + Send + 'static,
    ) {
        let jobs = self.clone();
        std::thread::spawn(move || {
            let msg = catch_unwind(AssertUnwindSafe(|| work(&jobs))).unwrap_or_else(|_| on_panic());
            jobs.send(msg);
        });
    }
}

pub const PANIC: &str = "internal error";
