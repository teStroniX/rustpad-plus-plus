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
    /// Dosyayı başka bir program değiştirdi; yenilensin mi?
    Changed { doc: DocId },
    /// Şifreli belge açılıyor. `wrong`: az önce yazılan parola açmadı.
    Unlock { doc: DocId, wrong: bool },
    /// Dosya şifrelenecek; yeni parola iki kez yazılır.
    Seal { path: PathBuf },
    /// Şifresi kaldırılacak dosyanın parolası.
    Unseal { path: PathBuf, wrong: bool },
    /// İçinde öğe bulunan kolay erişim klasörü listeden kaldırılıyor.
    RemoveFolder { id: u64, name: String },
    /// Klasör aramasının bütün sonuçları değiştirilecek.
    ReplaceInFolder,
    /// Yarıda duran Git işleminden vazgeçilecek.
    GitAbort { ongoing: crate::scm::Ongoing },
    /// Hazırlanmamış değişiklikler atılacak. `one`: tek dosyaysa adı.
    GitDiscard {
        act: crate::scm::Act,
        one: Option<String>,
        deletes: bool,
    },
    /// Çıkışta yedek yazılamadı.
    BackupFailed { error: String },
}

impl Prompt {
    /// Yanıtı bir parola olan soru.
    pub fn wants_password(&self) -> bool {
        matches!(
            self,
            Self::Unlock { .. } | Self::Seal { .. } | Self::Unseal { .. }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Kaydet / üzerine yaz / UTF-8 / yeniden yükle.
    Primary,
    /// Kaydetme / farklı kaydet / yine de çık.
    Secondary,
    Cancel,
}
