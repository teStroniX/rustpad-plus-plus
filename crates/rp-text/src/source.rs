//! Değişmez özgün içerik ve seyrek satır indeksi.
//!
//! Eşlenen dosyayı başka bir program yerinde değiştirebilir; o zaman içerik indeksle
//! uyuşmaz. Sorgular buna dayanıklıdır: panik olmaz, sonuçlar sınırlar içinde kalır ve
//! `rank`/`select` birbiriyle tutarlı ve sıralı kalacak biçimde blok sayısına kırpılır.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// İndeks bloğu: her blok için birikimli satır sonu sayısı tutulur.
pub(crate) const BLOCK: usize = 16 * 1024;
/// İş parçacıklarının bir seferde taradığı blok sayısı (1 MB).
const CHUNK: usize = 64;

pub(crate) enum Data {
    Mem(Vec<u8>),
    Map {
        map: memmap2::Mmap,
        /// İçeriğin başladığı yer (BOM atlanır).
        skip: usize,
        /// `map` alanından sonra düşer: eşlemeyi bekleyen dosyaları siler.
        _sweep: crate::replace::SweepOnDrop,
    },
}

impl Data {
    pub fn map(map: memmap2::Mmap, skip: usize) -> Self {
        Self::Map {
            map,
            skip,
            _sweep: crate::replace::SweepOnDrop,
        }
    }
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Mem(v) => v,
            Self::Map { map, skip, .. } => &map[*skip..],
        }
    }
}

pub(crate) fn count_newlines(data: &[u8]) -> usize {
    memchr::memchr_iter(b'\n', data).count()
}

pub(crate) struct Source {
    data: Data,
    /// `cum[i]`: ilk `i` bloktaki satır sonu sayısı. Yalnızca `i <= known` geçerlidir.
    cum: Box<[AtomicU64]>,
    known: AtomicUsize,
    cancel: AtomicBool,
}

impl Source {
    pub fn new(data: Data) -> Self {
        let blocks = data.bytes().len().div_ceil(BLOCK);
        Self {
            data,
            cum: (0..=blocks).map(|_| AtomicU64::new(0)).collect(),
            known: AtomicUsize::new(0),
            cancel: AtomicBool::new(false),
        }
    }
    pub fn bytes(&self) -> &[u8] {
        self.data.bytes()
    }
    fn blocks(&self) -> usize {
        self.cum.len() - 1
    }
    fn known(&self) -> usize {
        self.known.load(Ordering::Acquire)
    }
    fn cum(&self, block: usize) -> usize {
        self.cum[block].load(Ordering::Relaxed) as usize
    }
    pub fn ready(&self) -> bool {
        self.known() == self.blocks()
    }
    pub fn progress(&self) -> f32 {
        match self.blocks() {
            0 => 1.0,
            n => (self.known() as f64 / n as f64) as f32,
        }
    }
    /// Bilinen önek: (bayt uzunluğu, satır sonu sayısı).
    pub fn known_prefix(&self) -> (usize, usize) {
        let k = self.known();
        ((k * BLOCK).min(self.bytes().len()), self.cum(k))
    }

    /// `[0, offset)` içindeki satır sonu sayısı; `offset` bilinen önekte olmalı.
    pub fn rank(&self, offset: usize) -> usize {
        let b = offset / BLOCK;
        let n = self.cum(b) + count_newlines(&self.bytes()[b * BLOCK..offset]);
        if b < self.known() {
            n.min(self.cum(b + 1))
        } else {
            n
        }
    }
    pub fn count(&self, start: usize, end: usize) -> usize {
        if end - start <= BLOCK {
            count_newlines(&self.bytes()[start..end])
        } else {
            self.rank(end).saturating_sub(self.rank(start))
        }
    }
    /// `k`. (1 tabanlı) satır sonundan hemen sonraki ofset. Blokta o kadar satır sonu
    /// kalmadıysa blok sonu.
    pub fn select(&self, k: usize) -> usize {
        let (mut lo, mut hi) = (0, self.known());
        // cum[lo] < k <= cum[hi]
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if self.cum(mid) < k {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let start = lo * BLOCK;
        let end = (start + BLOCK).min(self.bytes().len());
        memchr::memchr_iter(b'\n', &self.bytes()[start..end])
            .nth(k.saturating_sub(self.cum(lo) + 1))
            .map_or(end, |i| start + i + 1)
    }

    fn block_count(&self, block: usize) -> u64 {
        let data = self.bytes();
        let start = block * BLOCK;
        count_newlines(&data[start..(start + BLOCK).min(data.len())]) as u64
    }
    /// İlk `upto` bloğu çağıran iş parçacığında indeksler.
    pub fn scan_head(&self, upto: usize) {
        for b in self.known()..upto.min(self.blocks()) {
            let sum = self.cum(b) as u64 + self.block_count(b);
            self.cum[b + 1].store(sum, Ordering::Relaxed);
            self.known.store(b + 1, Ordering::Release);
        }
    }
    /// Kalan blokları paralel tarar; bilinen önek sırayla büyür. İptalde yarıda kalır.
    pub fn scan_rest(&self) {
        let first = self.known();
        let chunks = (self.blocks() - first).div_ceil(CHUNK);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads = cores.min(8).min(chunks);
        if threads <= 1 {
            for c in 1..=chunks {
                if self.cancel.load(Ordering::Relaxed) {
                    return;
                }
                self.scan_head(first + c * CHUNK);
            }
            return;
        }
        let next = AtomicUsize::new(0);
        let done = Mutex::new((0usize, vec![false; chunks]));
        let worker = || {
            while !self.cancel.load(Ordering::Relaxed) {
                let c = next.fetch_add(1, Ordering::Relaxed);
                if c >= chunks {
                    return;
                }
                let start = first + c * CHUNK;
                for b in start..(start + CHUNK).min(self.blocks()) {
                    // Önce ham sayı yazılır; önek ilerlerken birikimliye çevrilir.
                    self.cum[b + 1].store(self.block_count(b), Ordering::Relaxed);
                }
                let mut g = done.lock().unwrap();
                g.1[c] = true;
                while g.0 < chunks && g.1[g.0] {
                    let start = first + g.0 * CHUNK;
                    let end = (start + CHUNK).min(self.blocks());
                    for b in start..end {
                        let sum = self.cum(b) as u64 + self.cum(b + 1) as u64;
                        self.cum[b + 1].store(sum, Ordering::Relaxed);
                    }
                    self.known.store(end, Ordering::Release);
                    g.0 += 1;
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 1..threads {
                // İş parçacığı açılamazsa kalan işi diğerleri bitirir.
                let _ = std::thread::Builder::new().spawn_scoped(s, worker);
            }
            worker();
        });
    }
}

/// `Snapshot` ve `Buffer`ların tuttuğu tutamaç. Sonuncusu düşünce indeksleyici durur;
/// indeksleyicinin kendisi yalnızca `Arc<Source>` tutar.
pub(crate) struct SourceHandle(Arc<Source>);

impl SourceHandle {
    /// İndeksi hemen tamamlar.
    pub fn indexed(data: Data) -> Self {
        let src = Source::new(data);
        src.scan_rest();
        Self(Arc::new(src))
    }
    /// İlk ekran için baştan 1 MB'ı indeksler, kalanını arka planda tarar.
    pub fn background(data: Data) -> Self {
        let src = Arc::new(Source::new(data));
        src.scan_head(CHUNK);
        if !src.ready() {
            let bg = src.clone();
            let spawned = std::thread::Builder::new()
                .name("rp-index".into())
                .spawn(move || bg.scan_rest());
            if spawned.is_err() {
                src.scan_rest();
            }
        }
        Self(src)
    }
    /// Yalnızca ilk `blocks` bloğu indekslenmiş kaynak (testler için).
    #[cfg(test)]
    pub fn partial(data: Data, blocks: usize) -> Self {
        let src = Source::new(data);
        src.scan_head(blocks);
        Self(Arc::new(src))
    }
    #[cfg(test)]
    pub fn weak(&self) -> std::sync::Weak<Source> {
        Arc::downgrade(&self.0)
    }
}

impl std::ops::Deref for SourceHandle {
    type Target = Source;
    fn deref(&self) -> &Source {
        &self.0
    }
}

impl Drop for SourceHandle {
    fn drop(&mut self) {
        self.0.cancel.store(true, Ordering::Relaxed);
    }
}
