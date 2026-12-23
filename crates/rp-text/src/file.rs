use crate::encoding::{self, EolScan, Verifier, Writer};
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

impl Eol {
    /// Satır sonu içermeyen dosyaya eklenecek satırlar için.
    pub const NATIVE: Self = if cfg!(windows) { Self::CrLf } else { Self::Lf };
}

impl Default for FileFormat {
    fn default() -> Self {
        Self {
            encoding: encoding_rs::UTF_8,
            bom: false,
            eol: Eol::NATIVE,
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
    /// Hiç düzenlemeden, algılanan (veya seçilen) kodlamayla kaydetmek dosyanın baytlarını
    /// aynen üretmez: bozuk baytlar, tek kalan UTF-16 baytı ya da aynı karakterin birden
    /// çok karşılığı olan kodlamalar (Shift_JIS, Big5, GBK...).
    pub lossy: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{}", io_message(.0, true))]
    Io(#[from] std::io::Error),
    /// İçerik hedef kodlamada gösterilemiyor; dosyaya dokunulmadı.
    #[error("içerik {encoding} kodlamasında gösterilemiyor (bayt {offset})")]
    Unencodable { encoding: &'static str, offset: usize },
    /// Hedef, beklenen halinden farklı; dosyaya dokunulmadı.
    #[error("dosya başka bir program tarafından değiştirildi")]
    Changed,
}

impl FileError {
    /// Kullanıcıya gösterilecek ileti. Türkçesi `Display` ile aynıdır.
    pub fn message(&self, turkish: bool) -> String {
        if turkish {
            return self.to_string();
        }
        match self {
            Self::Io(e) => io_message(e, false),
            Self::Unencodable { encoding, offset } => {
                format!("the content cannot be represented in {encoding} (byte {offset})")
            }
            Self::Changed => "the file was changed by another program".into(),
        }
    }
}

fn io_message(e: &io::Error, turkish: bool) -> String {
    use io::ErrorKind as K;
    // Windows'ta paylaşım ve kilit ihlalinin ayrı bir türü yoktur.
    let in_use = cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33 | 1224));
    let (tr, en) = match e.kind() {
        _ if in_use => (
            "dosya başka bir program tarafından kullanılıyor",
            "the file is in use by another program",
        ),
        K::NotFound => ("dosya veya klasör bulunamadı", "the file or folder was not found"),
        K::PermissionDenied => (
            "erişim engellendi; dosya salt okunur olabilir veya izniniz yok",
            "access denied; the file may be read-only or you lack permission",
        ),
        K::StorageFull | K::QuotaExceeded => ("diskte yeterli yer yok", "there is not enough disk space"),
        K::ReadOnlyFilesystem => ("disk yazmaya karşı korumalı", "the disk is write-protected"),
        // Kalanlarda işletim sisteminin kendi metni en açıklayıcı olandır.
        _ if turkish => return format!("dosya işlemi başarısız: {e}"),
        _ => return format!("the file operation failed: {e}"),
    };
    if turkish { tr } else { en }.into()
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
    let data = if big {
        map(&file, 0)?
    } else {
        let mut v = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut v)?;
        Data::Mem(v)
    };
    // Dosya bu arada büyümüş olabilir; damga okunan kadarını anlatır.
    let stamp = FileStamp {
        len: data.bytes().len() as u64,
        ..stamp
    };
    load(data, stamp, wanted, big)
}

/// Bellekteki dosya içeriğini açar (ör. şifresi çözülmüş). Diske hiçbir şey yazılmaz.
pub fn open_bytes(
    bytes: Vec<u8>,
    stamp: FileStamp,
    encoding: Option<Encoding>,
) -> Result<LoadedFile, FileError> {
    load(Data::Mem(bytes), stamp, encoding, false)
}

fn load(
    mut data: Data,
    stamp: FileStamp,
    wanted: Option<Encoding>,
    big: bool,
) -> Result<LoadedFile, FileError> {
    let bytes = data.bytes();
    let (mut encoding, bom_len) = match (wanted, encoding::bom(bytes)) {
        (None, Some(found)) => found,
        (Some(w), Some((e, n))) if w == e => (e, n),
        (Some(w), _) => (w, 0),
        (None, None) => (encoding::detect(bytes, big), 0),
    };
    let done = |data: Data, encoding: Encoding, eol: Option<Eol>, lossy: bool| LoadedFile {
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
        lossy,
    };

    if encoding != UTF_8 {
        let t = transcode(&bytes[bom_len..], encoding, big)?;
        // Tahmin tutmadıysa baytları bozmak yerine ham içerik gösterilir.
        if !(t.errors && wanted.is_none() && bom_len == 0) {
            return Ok(done(t.data, encoding, t.eol, !t.exact));
        }
        encoding = UTF_8;
    }

    let body = &bytes[bom_len..];
    let eol = raw_eol(body);
    if eol == Some(Eol::Cr) && big {
        let t = transcode(body, UTF_8, true)?;
        return Ok(done(t.data, encoding, t.eol, false));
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
    Ok(done(data, encoding, eol, false))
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

struct Transcoded {
    data: Data,
    eol: Option<Eol>,
    /// Karşılığı olmayan bayt var.
    errors: bool,
    /// Geri çevrilince aynı baytlar çıkıyor.
    exact: bool,
}

/// UTF-8'e çevirir ve CR-only metni LF yapar: küçükse belleğe, büyükse geçici dosyaya.
fn transcode(src: &[u8], encoding: Encoding, big: bool) -> Result<Transcoded, FileError> {
    let mut scan = EolScan::default();
    let mut verify = Verifier::new(src, encoding);
    // Çevrilecek bir şey yoksa akış aynen kopyalanır (büyük CR-only UTF-8).
    let mut run = |sink: &mut dyn FnMut(&[u8]) -> io::Result<()>| {
        let mut tee = |c: &[u8]| {
            scan.feed(c);
            verify.feed(c);
            sink(c)
        };
        if encoding == UTF_8 {
            src.chunks(MB).try_for_each(&mut tee).map(|()| false)
        } else {
            encoding::decode(src, encoding, &mut tee)
        }
    };
    let (data, errors) = if big {
        // Windows'ta tutamaç kapanınca (süreç çökse de) silinir.
        let mut tmp = tempfile::tempfile()?;
        let errors = run(&mut |c| tmp.write_all(c))?;
        if tmp.metadata()?.len() == 0 {
            (Data::Mem(Vec::new()), errors)
        } else {
            if scan.eol() == Some(Eol::Cr) {
                // GÜVENLİK: geçici dosyayı yalnızca bu süreç kullanır.
                cr_to_lf(&mut unsafe { memmap2::MmapMut::map_mut(&tmp)? });
            }
            (map(&tmp, 0)?, errors)
        }
    } else {
        let mut out = Vec::with_capacity(src.len());
        let errors = run(&mut |c| {
            out.extend_from_slice(c);
            Ok(())
        })?;
        if scan.eol() == Some(Eol::Cr) {
            cr_to_lf(&mut out);
        }
        (Data::Mem(out), errors)
    };
    Ok(Transcoded {
        data,
        eol: scan.eol(),
        errors,
        exact: !errors && verify.finish(),
    })
}

/// Görüntüyü güvenli biçimde (geçici dosya + yer değiştirme) kaydeder. Arka plan iş parçacığından çağrılabilir.
///
/// Sembolik bağ izlenir. Yeni içerik diske işlenmeden hedefe dokunulmaz; hata halinde hedef
/// olduğu gibi kalır. Kaydedilen görüntü hedefin kendisine eşli olabilir.
pub fn save(snapshot: &Snapshot, path: &Path, format: &FileFormat) -> Result<FileStamp, FileError> {
    save_checked(snapshot, path, format, None)
}

/// `save` gibidir; ayrıca hedef `expected` halinde değilse `FileError::Changed` döner ve hedefe
/// dokunmaz. Denetim yazmadan önce ve yer değiştirmeden hemen önce yapılır. `None`: denetim yok.
///
/// Hedef artık yoksa (silinmiş, taşınmış) ezilecek bir şey olmadığından dosya yeniden
/// oluşturulur; bu `Changed` sayılmaz.
pub fn save_checked(
    snapshot: &Snapshot,
    path: &Path,
    format: &FileFormat,
    expected: Option<FileStamp>,
) -> Result<FileStamp, FileError> {
    save_with(snapshot, path, format, expected, || {})
}

/// `save_checked` gibidir; hazır baytları (ör. şifreli) yazar.
pub fn save_bytes(bytes: &[u8], path: &Path, expected: Option<FileStamp>) -> Result<FileStamp, FileError> {
    replace_with(path, expected, |mut f| Ok(f.write_all(bytes)?), || {})
}

/// Diske yazılacak baytlar.
pub fn to_bytes(snapshot: &Snapshot, format: &FileFormat) -> Result<Vec<u8>, FileError> {
    let mut out = Vec::with_capacity(snapshot.len());
    write_to(snapshot, &mut out, format)?;
    Ok(out)
}

/// `written`: içerik yazıldıktan sonra, son denetimden önce çağrılır (testler için).
pub(crate) fn save_with(
    snapshot: &Snapshot,
    path: &Path,
    format: &FileFormat,
    expected: Option<FileStamp>,
    written: impl FnOnce(),
) -> Result<FileStamp, FileError> {
    let content = |f: &File| write_to(snapshot, BufWriter::with_capacity(MB, f), format);
    replace_with(path, expected, content, written)
}

fn replace_with(
    path: &Path,
    expected: Option<FileStamp>,
    content: impl FnOnce(&File) -> Result<(), FileError>,
    written: impl FnOnce(),
) -> Result<FileStamp, FileError> {
    let target = follow_links(path)?;
    // Yer değiştirme salt okunur hedefi de ezebilirdi; yazma izni önceden denetlenir.
    match OpenOptions::new().write(true).open(&target) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let check = || match (expected, FileStamp::of(&target)) {
        (None, _) => Ok(()),
        (Some(want), Ok(now)) if want == now => Ok(()),
        (Some(_), Ok(_)) => Err(FileError::Changed),
        (Some(_), Err(e)) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        (Some(_), Err(e)) => Err(e.into()),
    };
    check()?;
    let tmp = replace::temp_for(&target)?;
    content(tmp.as_file())?;
    tmp.as_file().sync_all()?;
    written();
    replace::commit(tmp, &target, check)?;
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

fn write_to(snapshot: &Snapshot, out: impl Write, format: &FileFormat) -> Result<(), FileError> {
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
