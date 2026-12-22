//! Eklenen metnin deposu: yalnızca sona yazılır, yazılmış bayt taşınmaz ve değişmez.
//! Böylece görüntüler kopyasız paylaşır.

use crate::source::count_newlines;
use crate::tree::{PIECE_MAX, Piece};
use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// İlk kovanın boyutu; her kova öncekinin iki katıdır.
const BASE: usize = 4096;
const BUCKETS: usize = 44;

type Bucket = Box<[UnsafeCell<MaybeUninit<u8>>]>;

pub(crate) struct AddStore {
    buckets: [OnceLock<Bucket>; BUCKETS],
    /// Yazımı bitmiş bayt sayısı; bunun altı bir daha değişmez.
    published: AtomicUsize,
}

// GÜVENLİK: `published` altındaki baytlar değişmez, üstüne yalnızca tek yazar (`AddWriter`) yazar.
unsafe impl Send for AddStore {}
unsafe impl Sync for AddStore {}

/// (kova, kova içi ofset)
fn locate(off: usize) -> (usize, usize) {
    let bucket = (off / BASE + 1).ilog2() as usize;
    (bucket, off - BASE * ((1 << bucket) - 1))
}

impl AddStore {
    pub fn get(&self, off: usize, len: usize) -> &[u8] {
        assert!(off + len <= self.published.load(Ordering::Acquire));
        if len == 0 {
            return &[];
        }
        let (b, start) = locate(off);
        let cells = &self.buckets[b].get().expect("kova ayrılmış olmalı")[start..start + len];
        // GÜVENLİK: aralık yayımlanmış, yani yazılmış ve artık değişmez.
        unsafe { std::slice::from_raw_parts(cells.as_ptr().cast::<u8>(), len) }
    }
    /// İki aralık bellekte kesintisiz mi (aynı kovada mı)?
    pub fn contiguous(end: usize) -> bool {
        locate(end).1 != 0
    }
}

/// Deponun tek yazarı; kopyalanamaz.
pub(crate) struct AddWriter {
    store: Arc<AddStore>,
}

impl AddWriter {
    pub fn new() -> Self {
        Self {
            store: Arc::new(AddStore {
                buckets: [const { OnceLock::new() }; BUCKETS],
                published: AtomicUsize::new(0),
            }),
        }
    }
    pub fn store(&self) -> &Arc<AddStore> {
        &self.store
    }
    /// Metni ekler; en çok `PIECE_MAX` baytlık parçaları `out`a yazar.
    pub fn append(&mut self, mut text: &[u8], out: &mut Vec<Piece>) {
        while !text.is_empty() {
            let off = self.store.published.load(Ordering::Relaxed);
            let (b, start) = locate(off);
            let cap = BASE << b;
            let bucket = self.store.buckets[b].get_or_init(|| {
                let raw = Box::into_raw(Box::<[u8]>::new_uninit_slice(cap));
                // GÜVENLİK: `UnsafeCell<T>` ile `T` aynı bellek düzenindedir.
                unsafe { Box::from_raw(raw as *mut [UnsafeCell<MaybeUninit<u8>>]) }
            });
            let n = text.len().min(PIECE_MAX).min(cap - start);
            let dst = bucket[start..start + n].as_ptr();
            // GÜVENLİK: aralık henüz yayımlanmadı, okuyan yok; tek yazar `&mut self`.
            unsafe {
                std::ptr::copy_nonoverlapping(text.as_ptr(), UnsafeCell::raw_get(dst).cast::<u8>(), n);
            }
            self.store.published.store(off + n, Ordering::Release);
            out.push(Piece::added(off, n, count_newlines(&text[..n])));
            text = &text[n..];
        }
    }
}
