//! Buffer ve klasör araması. ORTAK SÖZLEŞME: public imzaları yalnızca proje lideri değiştirir.
//!
//! Arama belgeyi pencere pencere tarar; pencere tek parçadaysa kopyalanmaz (bkz. `scan`).
//!
//! **Uzunluk sınırı.** Düz metin ve uzunluğu üstten sınırlı regex eşleşmeleri her uzunlukta
//! bulunur. `.*` gibi sınırsız desenlerde yalnızca [`MAX_REGEX_SPAN`] bayta kadar olan
//! eşleşmeler garantilidir; daha uzunu kısalabilir veya bulunmayabilir.
//!
//! **Satır sonları.** `^` ve `$` satır başı/sonudur, `$` `\r\n` öncesinde de eşleşir, `.` `\r`
//! ve `\n` ile eşleşmez. Tek başına `\r` regex için satır sonu sayılır.
//!
//! **Harf duyarsızlık.** Unicode basit eşleme kullanılır. Ek olarak `i`, `ı`, `I`, `İ` birbirine
//! eşittir: "istanbul" hem "ISTANBUL" hem "İSTANBUL" bulur, karşılığında "sınır" ile "sinir"
//! ayrılmaz. Ayırmak için harf duyarlı arama gerekir.
mod error;
mod folder;
mod merge;
mod pattern;
mod replace;
mod scan;

pub use error::{PatternError, SearchError};
pub use folder::search_folder;

use pattern::Compiled;
use rp_text::{Edit, Snapshot};
use scan::{Limits, Scan};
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

/// Uzunluğu sınırsız regex'lerde bulunması garanti edilen en uzun eşleşme.
pub const MAX_REGEX_SPAN: usize = 4 << 20;

#[derive(Clone)]
pub struct Matcher {
    c: Compiled,
    limits: Limits,
}

impl Matcher {
    pub fn new(query: &Query) -> Result<Self, SearchError> {
        Ok(Self {
            c: Compiled::new(query).map_err(SearchError::BadPattern)?,
            limits: Limits::default(),
        })
    }
    fn scan<'a, S: scan::Source>(&'a self, src: &'a S, cancel: &'a Cancel) -> Scan<'a, S> {
        Scan {
            src,
            c: &self.c,
            limits: self.limits,
            cancel,
        }
    }
    /// `from` konumunda veya sonrasında başlayan ilk eşleşme. Başa sarmaz.
    /// Boş eşleşmeden (ör. `^`) sonra ilerlemek için çağıran `from`u bir karakter artırmalıdır.
    pub fn find_next(&self, s: &Snapshot, from: usize, c: &Cancel) -> Option<Range<usize>> {
        self.scan(s, c).first(from)
    }
    /// `before` konumunda veya öncesinde biten son eşleşme. Sona sarmaz.
    /// Boş eşleşmeden sonra gerilemek için çağıran `before`u bir karakter azaltmalıdır.
    pub fn find_prev(&self, s: &Snapshot, before: usize, c: &Cancel) -> Option<Range<usize>> {
        self.scan(s, c).last(before)
    }
    /// Aralıktaki eşleşmeleri sırayla verir; `on_match` `false` dönerse durur.
    /// Eşleşmeler aralığın dışına taşmaz, ama `^`, `$`, `\b` aralık dışındaki metni görür.
    pub fn for_each(
        &self,
        s: &Snapshot,
        range: Range<usize>,
        c: &Cancel,
        on_match: &mut dyn FnMut(Range<usize>) -> bool,
    ) {
        self.scan(s, c).each(range, on_match);
    }
    /// Aralıktaki tüm değiştirmeler; iptal edilirse `None`. Regex modunda `$1`, `${ad}`, `$$`,
    /// `\1`, `\n`, `\r`, `\t`, `\\` desteklenir; tanımsız grup olduğu gibi yazılır.
    ///
    /// Çok sayıda eşleşmede yakın değiştirmeler tek düzenlemede toplanır; `edits.len()` eşleşme
    /// sayısı değildir. Sayı ve imleç konumu gerekiyorsa [`Self::replace_all_mapped`] kullanılır.
    pub fn replace_all(
        &self,
        s: &Snapshot,
        range: Range<usize>,
        replacement: &str,
        c: &Cancel,
    ) -> Option<Vec<Edit>> {
        Some(self.replace_all_mapped(s, range, replacement, &[], c)?.edits)
    }
    /// `replace_all` gibi; ayrıca eşleşme sayısını ve `positions` konumlarının (ör. imleçler)
    /// değiştirme sonrasındaki yerlerini verir.
    pub fn replace_all_mapped(
        &self,
        s: &Snapshot,
        range: Range<usize>,
        replacement: &str,
        positions: &[usize],
        c: &Cancel,
    ) -> Option<Replacements> {
        replace::replace_all(&self.scan(s, c), range, replacement, positions, merge::MAX_EDITS)
    }
    /// Tek eşleşmenin değiştirme metni.
    pub fn expand(&self, s: &Snapshot, m: Range<usize>, replacement: &str) -> Vec<u8> {
        replace::expand(&self.c, s, m, replacement)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacements {
    pub edits: Vec<Edit>,
    /// Değiştirilen eşleşme sayısı; birleştirme yüzünden `edits.len()`den büyük olabilir.
    pub count: usize,
    /// İstenen konumların yeni yerleri, verildikleri sırayla.
    pub positions: Vec<usize>,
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

#[cfg(test)]
mod tests;
