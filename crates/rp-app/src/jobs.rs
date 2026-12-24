//! Arka plan işleri ve arayüze dönen iletiler.
use crate::documents::{DocId, DocKey};
use crate::files::{DiskChange, Opened, SaveOutcome};
use crate::folder_search::FolderMsg;
use crate::i18n::{Lang, T};
use crate::quick::FileState;
use crate::search::SearchMsg;
use crate::sidebar::DirMsg;
use crate::vault::{Moved, Secret};
use rp_ops::{Change, OpError};
use rp_text::{Eol, FileError};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Msg {
    Loaded {
        doc: DocId,
        generation: u32,
        result: Result<Opened, Fault>,
    },
    /// Oturumdan geri yüklenen kaydedilmemiş içerik.
    Restored {
        doc: DocId,
        result: Result<(Vec<u8>, Option<Arc<Secret>>), Fault>,
    },
    Saved {
        doc: DocId,
        outcome: SaveOutcome,
    },
    /// Diskteki hali değişen belgeler; `None` dosya silinmiş demektir.
    Disk(Vec<DiskChange>),
    /// Takip edilen dosyanın yeni bölümü; `None` ise baştan yüklenmelidir.
    Grown {
        key: DocKey,
        result: Option<rp_text::Appended>,
    },
    Filtered(crate::filter::Filtered),
    Words(crate::complete::Words),
    Table(crate::ui::table::TableMsg),
    Tree(crate::ui::json_tree::TreeMsg),
    Http(crate::http::client::HttpMsg),
    Git(crate::git::GitMsg),
    Scm(crate::scm::ScmMsg),
    Update(crate::update::UpdateMsg),
    Dialog(DialogResult),
    Op {
        key: DocKey,
        /// Hata `None` ise iş çöktü.
        result: Result<Change, Option<OpError>>,
        /// Satır sonu dönüşümüyse yeni biçim.
        eol: Option<Eol>,
    },
    /// Taşınan konumlar ve geçilen adım sayısı; `None` ise iş çöktü.
    Relocated {
        id: u64,
        result: Option<(usize, Vec<Option<Vec<crate::relocate::Place>>>)>,
    },
    /// Karşılaştırma sonucu; `None` ise iş çöktü.
    Compared {
        id: u64,
        options: rp_diff::Options,
        result: Option<Box<([DocKey; 2], rp_diff::Comparison)>>,
    },
    Search(SearchMsg),
    Folder(FolderMsg),
    FolderReplace(crate::folder_replace::ReplaceMsg),
    Files(crate::quick_open::Listed),
    Outlined(crate::outline::Outlined),
    Dir(DirMsg),
    /// Kolay erişimdeki dosyaların durumu.
    Quick(HashMap<PathBuf, FileState>),
    /// Dosya şifrelendi ya da şifresi kaldırıldı. `asked`: parolayı kullanıcı yazdı.
    Sealed {
        path: PathBuf,
        asked: bool,
        result: Result<Moved, Fault>,
    },
    Backup(Result<(), Fault>),
    /// Başka bir süreçten gelen açma isteği.
    Open(crate::instance::Request),
}

pub enum DialogResult {
    Open(Vec<PathBuf>),
    Folder(Option<PathBuf>),
    SearchFolder(Option<PathBuf>),
    SaveAs(DocId, Option<PathBuf>),
    /// Belgeyle karşılaştırılacak dosya.
    Compare(DocId, Option<PathBuf>),
    /// Kolay erişimdeki klasöre (yoksa köke) eklenecek dosyalar.
    Quick(Vec<PathBuf>, Option<u64>),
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
    pub fn context(&self) -> &egui::Context {
        &self.ctx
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

/// Arka plan hatası; metni gösterilirken arayüz dilinde üretilir.
#[derive(Debug)]
pub enum Fault {
    /// İş çöktü.
    Panic,
    File(FileError),
    /// Şifreli; bilinen parolaların hiçbiri açmıyor.
    Locked,
    /// Şifreli içerik bozuk ya da desteklenmeyen türde.
    Damaged,
    /// Şifreli dosyalar belleğe sığacak boyutta olmalıdır.
    TooLarge,
    /// Yazılacak dosya zaten var.
    Exists(String),
}

impl From<FileError> for Fault {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}

impl From<std::io::Error> for Fault {
    fn from(e: std::io::Error) -> Self {
        Self::File(e.into())
    }
}

impl Fault {
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Self::Panic => lang.t(T::InternalError).to_owned(),
            Self::File(e) => e.message(lang.is_turkish()),
            Self::Locked => lang.t(T::WrongPassword).to_owned(),
            Self::Damaged => lang.t(T::SealedDamaged).to_owned(),
            Self::TooLarge => lang.t(T::SealedTooLarge).to_owned(),
            Self::Exists(p) => crate::i18n::fill(lang.t(T::FileExists), &[p]),
        }
    }
}
