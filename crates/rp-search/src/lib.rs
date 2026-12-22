//! Buffer ve klasör araması. ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
use rp_text::{Edit, Snapshot};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub pattern: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("geçersiz ifade: {0}")]
    BadPattern(String),
}

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone)]
pub struct Matcher {}

impl Matcher {
    pub fn new(_query: &Query) -> Result<Self, SearchError> {
        Ok(Self {})
    }
    /// `from` konumunda veya sonrasında başlayan ilk eşleşme. Başa sarmaz.
    pub fn find_next(&self, _s: &Snapshot, _from: usize, _c: &Cancel) -> Option<Range<usize>> {
        None
    }
    /// `before` konumunda veya öncesinde biten son eşleşme. Sona sarmaz.
    pub fn find_prev(&self, _s: &Snapshot, _before: usize, _c: &Cancel) -> Option<Range<usize>> {
        None
    }
    /// Aralıktaki eşleşmeleri sırayla verir; `on_match` `false` dönerse durur.
    pub fn for_each(
        &self,
        _s: &Snapshot,
        _range: Range<usize>,
        _c: &Cancel,
        _on_match: &mut dyn FnMut(Range<usize>) -> bool,
    ) {
    }
    /// Aralıktaki tüm değiştirmeler; iptal edilirse `None`. Regex modunda `$1`, `${ad}`, `\n`, `\t` desteklenir.
    pub fn replace_all(
        &self,
        _s: &Snapshot,
        _range: Range<usize>,
        _replacement: &str,
        _c: &Cancel,
    ) -> Option<Vec<Edit>> {
        Some(vec![])
    }
    /// Tek eşleşmenin değiştirme metni.
    pub fn expand(&self, _s: &Snapshot, _m: Range<usize>, replacement: &str) -> Vec<u8> {
        replacement.as_bytes().to_vec()
    }
}

#[derive(Clone, Debug)]
pub struct FolderQuery {
    pub root: PathBuf,
    pub query: Query,
    /// `*.rs;*.toml` gibi; boşsa tüm dosyalar.
    pub globs: String,
    pub respect_gitignore: bool,
}

#[derive(Clone, Debug)]
pub struct FolderHit {
    pub path: PathBuf,
    /// 0 tabanlı satır.
    pub line: usize,
    /// Satır metni, uzun satırda eşleşme çevresinden kırpılmış.
    pub text: String,
    /// `text` içindeki eşleşme.
    pub highlight: Range<usize>,
    /// Dosyanın UTF-8 bellek görüntüsündeki eşleşme.
    pub range: Range<usize>,
}

/// Klasörü paralel tarar. İkili dosyaları atlar. `sink` birden çok iş parçacığından çağrılır.
pub fn search_folder(
    _q: &FolderQuery,
    _c: &Cancel,
    _sink: &(dyn Fn(FolderHit) + Sync),
) -> Result<(), SearchError> {
    Ok(())
}
