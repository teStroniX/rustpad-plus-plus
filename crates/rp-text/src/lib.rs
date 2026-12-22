//! Rustpad++ metin çekirdeği. Tüm konumlar bayt ofsetidir; içerik geçerli UTF-8 olmayabilir.
//!
//! ORTAK SÖZLEŞME: buradaki public imzaları yalnızca proje lideri değiştirir.
//! Bu dosyadaki gerçekleme geçici ve basittir; piece tree ile değiştirilecektir.

mod buffer;
mod file;

pub use buffer::{Buffer, Edit, EditError, Selection, Snapshot, UndoOutcome};
pub use file::{Encoding, Eol, FileError, FileFormat, FileStamp, LoadedFile, open, save};
