//! Kullanıcı kararı bekleyen kipsel sorular.
use crate::documents::DocId;
use rp_text::Encoding;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum Prompt {
    /// Kaydedilmemiş sekme kapatılıyor.
    Close { doc: DocId },
    /// Yedeklenmeyecek kirli belgelerle çıkılıyor.
    Quit { docs: Vec<DocId> },
    /// Dosya diskte değişmiş; üzerine yazılsın mı?
    Conflict { doc: DocId, path: PathBuf, close: bool },
    /// İçerik seçili kodlamaya sığmıyor.
    Unencodable {
        doc: DocId,
        path: PathBuf,
        encoding: &'static str,
        close: bool,
    },
    /// Dosya bu kodlamada birebir geri yazılamıyor.
    Lossy { doc: DocId, path: PathBuf },
    /// Yeniden yükleme kaydedilmemiş değişiklikleri siler.
    Reload { doc: DocId, encoding: Option<Encoding> },
    /// Çıkışta yedek yazılamadı.
    BackupFailed { error: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Kaydet / üzerine yaz / UTF-8 / yeniden yükle.
    Primary,
    /// Kaydetme / farklı kaydet / yine de çık.
    Secondary,
    Cancel,
}
