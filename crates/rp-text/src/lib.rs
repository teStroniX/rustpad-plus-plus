//! Rustpad++ metin çekirdeği. Tüm konumlar bayt ofsetidir; içerik geçerli UTF-8 olmayabilir.
//!
//! ORTAK SÖZLEŞME: buradaki public imzaları yalnızca proje lideri değiştirir.
//!
//! Yapı: `source` (değişmez özgün içerik + seyrek satır indeksi), `adds` (yalnızca sona
//! eklenen metin deposu), `tree` (kalıcı piece tree), `buffer` (belge ve geri alma),
//! `encoding` (algılama, dönüştürme), `file` (açma, kaydetme), `replace` (atomik yer değiştirme).

mod adds;
mod append;
mod buffer;
mod encoding;
mod file;
mod replace;
mod source;
#[cfg(test)]
mod tests;
mod tree;

pub use append::{Appended, read_appended};
pub use buffer::{Buffer, Edit, EditError, Selection, Snapshot, UndoOutcome};
pub use file::{
    Encoding, Eol, FileError, FileFormat, FileStamp, LoadedFile, open, open_bytes, save, save_bytes,
    save_checked, to_bytes,
};
