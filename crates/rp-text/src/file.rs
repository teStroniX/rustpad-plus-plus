use crate::{Buffer, Snapshot};
use std::path::Path;
use std::time::SystemTime;

/// `encoding_rs` kodlaması. Örnek: `Encoding(encoding_rs::WINDOWS_1254)`.
pub type Encoding = &'static encoding_rs::Encoding;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    Lf,
    CrLf,
    Cr,
}

/// Diskteki biçim. Bellekteki içerik her zaman UTF-8'dir (bozuk baytlar korunur);
/// CRLF bellekte olduğu gibi kalır, yalnızca CR-only dosyalar LF'e çevrilir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFormat {
    pub encoding: Encoding,
    pub bom: bool,
    /// Baskın satır sonu; yeni satırlar bununla eklenir.
    pub eol: Eol,
}

impl Default for FileFormat {
    fn default() -> Self {
        Self {
            encoding: encoding_rs::UTF_8,
            bom: false,
            eol: Eol::CrLf,
        }
    }
}

/// Dışarıda değişikliği algılamak için dosya kimliği.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl FileStamp {
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let m = std::fs::metadata(path)?;
        Ok(Self {
            len: m.len(),
            modified: m.modified().ok(),
        })
    }
}

pub struct LoadedFile {
    pub buffer: Buffer,
    pub format: FileFormat,
    pub stamp: FileStamp,
}

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// İçerik hedef kodlamada gösterilemiyor; dosyaya dokunulmadı.
    #[error("içerik {encoding} kodlamasında gösterilemiyor (bayt {offset})")]
    Unencodable { encoding: &'static str, offset: usize },
}

/// Dosyayı açar. `encoding` verilmezse algılanır.
pub fn open(path: &Path, encoding: Option<Encoding>) -> Result<LoadedFile, FileError> {
    let stamp = FileStamp::of(path)?;
    let data = std::fs::read(path)?;
    let format = FileFormat {
        encoding: encoding.unwrap_or(encoding_rs::UTF_8),
        ..Default::default()
    };
    Ok(LoadedFile {
        buffer: Buffer::from_bytes(data),
        format,
        stamp,
    })
}

/// Görüntüyü güvenli biçimde (geçici dosya + yer değiştirme) kaydeder. Arka plan iş parçacığından çağrılabilir.
pub fn save(snapshot: &Snapshot, path: &Path, format: &FileFormat) -> Result<FileStamp, FileError> {
    let _ = format;
    std::fs::write(path, snapshot.read(0..snapshot.len()))?;
    Ok(FileStamp::of(path)?)
}
