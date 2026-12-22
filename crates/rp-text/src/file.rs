use crate::encoding::{self, EolScan, Writer};
use crate::source::{Data, SourceHandle};
use crate::{Buffer, Snapshot, replace};
use encoding_rs::UTF_8;
use memmap2::Mmap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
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

/// Bu boyuttan itibaren dosya belleğe okunmaz, eşlenir.
const MAP_LIMIT: u64 = 64 << 20;
const MB: usize = 1 << 20;

/// Dosyayı açar. `encoding` verilmezse algılanır.
///
/// 64 MB ve üstü UTF-8 dosya hemen döner, satır indeksi arka planda kurulur. UTF-8 olmayan
/// veya CR-only büyük dosya önce geçici dosyaya çevrilir; bu süre dosya boyutuyla artar.
pub fn open(path: &Path, encoding: Option<Encoding>) -> Result<LoadedFile, FileError> {
    open_with(path, encoding, MAP_LIMIT)
}

pub(crate) fn open_with(
    path: &Path,
    wanted: Option<Encoding>,
    map_limit: u64,
) -> Result<LoadedFile, FileError> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let stamp = FileStamp {
        len: meta.len(),
        modified: meta.modified().ok(),
    };
    let big = meta.len() >= map_limit.max(1);
    let mut data = if big {
        map(&file, 0)?
    } else {
        let mut v = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut v)?;
        Data::Mem(v)
    };
    let bytes = data.bytes();
    let (mut encoding, bom_len) = match (wanted, encoding::bom(bytes)) {
        (None, Some(found)) => found,
        (Some(w), Some((e, n))) if w == e => (e, n),
        (Some(w), _) => (w, 0),
        (None, None) => (encoding::detect(bytes, big), 0),
    };
    let done = |data: Data, encoding: Encoding, eol: Option<Eol>| LoadedFile {
        buffer: Buffer::from_source(match data {
            Data::Mem(_) => SourceHandle::indexed(data),
            Data::Map { .. } => SourceHandle::background(data),
        }),
        format: FileFormat {
            encoding,
            bom: bom_len > 0,
            eol: eol.unwrap_or(FileFormat::default().eol),
        },
        stamp,
    };

    if encoding != UTF_8 {
        let (text, eol, lossy) = transcode(&bytes[bom_len..], encoding, big)?;
        // Tahmin tutmadıysa baytları bozmak yerine ham içerik gösterilir.
        if !(lossy && wanted.is_none() && bom_len == 0) {
            return Ok(done(text, encoding, eol));
        }
        encoding = UTF_8;
    }

    let body = &bytes[bom_len..];
    let eol = raw_eol(body);
    if eol == Some(Eol::Cr) && big {
        let (text, ..) = transcode(body, UTF_8, true)?;
        return Ok(done(text, encoding, eol));
    }
    match &mut data {
        Data::Map { skip, .. } => *skip = bom_len,
        Data::Mem(v) => {
            v.drain(..bom_len);
            if eol == Some(Eol::Cr) {
                cr_to_lf(v);
            }
        }
    }
    Ok(done(data, encoding, eol))
}

fn map(file: &File, skip: usize) -> io::Result<Data> {
    // GÜVENLİK: eşleme salt okunurdur. Başka bir programın dosyayı yerinde değiştirmesi
    // engellenemez; içerik bayt olarak ele alındığından bellek güvenliği etkilenmez.
    Ok(Data::map(unsafe { Mmap::map(file)? }, skip))
}

fn cr_to_lf(data: &mut [u8]) {
    data.iter_mut().filter(|b| **b == b'\r').for_each(|b| *b = b'\n');
}

/// Baskın satır sonu. İlk 1 MB'a bakılır; satır sonu yoksa 16 MB'a kadar aranır.
fn raw_eol(body: &[u8]) -> Option<Eol> {
    let mut scan = EolScan::default();
    let mut chunks = body.chunks(MB);
    for c in chunks.by_ref().take(16) {
        scan.feed(c);
        if scan.eol().is_some() {
            break;
        }
    }
    // CR-only kararı tüm dosyada `\n` olmamasını gerektirir.
    if scan.eol() == Some(Eol::Cr) && chunks.any(|c| memchr::memchr(b'\n', c).is_some()) {
        return Some(Eol::Lf);
    }
    scan.eol()
}

/// UTF-8'e çevirir ve CR-only metni LF yapar: küçükse belleğe, büyükse geçici dosyaya.
/// Üçüncü değer, karşılığı olmayan bayt bulunup bulunmadığıdır.
fn transcode(src: &[u8], encoding: Encoding, big: bool) -> Result<(Data, Option<Eol>, bool), FileError> {
    let mut scan = EolScan::default();
    // Çevrilecek bir şey yoksa akış aynen kopyalanır (büyük CR-only UTF-8).
    let mut run = |sink: &mut dyn FnMut(&[u8]) -> io::Result<()>| {
        let mut tee = |c: &[u8]| {
            scan.feed(c);
            sink(c)
        };
        if encoding == UTF_8 {
            src.chunks(MB).try_for_each(&mut tee).map(|()| false)
        } else {
            encoding::decode(src, encoding, &mut tee)
        }
    };
    if !big {
        let mut out = Vec::with_capacity(src.len());
        let lossy = run(&mut |c| {
            out.extend_from_slice(c);
            Ok(())
        })?;
        let eol = scan.eol();
        if eol == Some(Eol::Cr) {
            cr_to_lf(&mut out);
        }
        return Ok((Data::Mem(out), eol, lossy));
    }
    // Windows'ta tutamaç kapanınca (süreç çökse de) silinir.
    let mut tmp = tempfile::tempfile()?;
    let lossy = run(&mut |c| tmp.write_all(c))?;
    let eol = scan.eol();
    if tmp.metadata()?.len() == 0 {
        return Ok((Data::Mem(Vec::new()), eol, lossy));
    }
    if eol == Some(Eol::Cr) {
        // GÜVENLİK: geçici dosyayı yalnızca bu süreç kullanır.
        cr_to_lf(&mut unsafe { memmap2::MmapMut::map_mut(&tmp)? });
    }
    Ok((map(&tmp, 0)?, eol, lossy))
}

/// Görüntüyü güvenli biçimde (geçici dosya + yer değiştirme) kaydeder. Arka plan iş parçacığından çağrılabilir.
///
/// Sembolik bağ izlenir. Yeni içerik diske işlenmeden hedefe dokunulmaz; hata halinde hedef
/// olduğu gibi kalır. Kaydedilen görüntü hedefin kendisine eşli olabilir.
pub fn save(snapshot: &Snapshot, path: &Path, format: &FileFormat) -> Result<FileStamp, FileError> {
    let target = follow_links(path)?;
    // Yer değiştirme salt okunur hedefi de ezebilirdi; yazma izni önceden denetlenir.
    match OpenOptions::new().write(true).open(&target) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let tmp = replace::temp_for(&target)?;
    write_to(snapshot, tmp.as_file(), format)?;
    tmp.as_file().sync_all()?;
    replace::commit(tmp, &target)?;
    Ok(FileStamp::of(&target)?)
}

fn follow_links(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        if !path.is_symlink() {
            return Ok(path);
        }
        let link = std::fs::read_link(&path)?;
        path = path.parent().unwrap_or(Path::new("")).join(link);
    }
    Err(io::Error::other("sembolik bağ döngüsü"))
}

fn write_to(snapshot: &Snapshot, file: &File, format: &FileFormat) -> Result<(), FileError> {
    let out = BufWriter::with_capacity(MB, file);
    let mut w = Writer::new(out, format.encoding, format.bom, format.eol == Eol::Cr)?;
    let len = snapshot.len();
    if w.is_raw() {
        for c in snapshot.chunks(0..len) {
            c.chunks(8 * MB).try_for_each(|c| w.raw(c))?;
        }
    } else {
        let mut buf = Vec::with_capacity(MB);
        let mut pos = 0;
        while pos < len {
            let end = (pos + MB).min(len);
            buf.clear();
            snapshot.chunks(pos..end).for_each(|c| buf.extend_from_slice(c));
            pos += w.window(&buf, pos, end == len)?;
        }
    }
    w.finish()?;
    Ok(())
}
