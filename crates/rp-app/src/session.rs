//! Oturum ve kaydedilmemiş içeriğin yedeği.
//!
//! Her çalışan örnek `backup/slot-N` klasörünü `lock` dosyasını kilitleyerek sahiplenir.
//! Önce içerik dosyaları, sonra onlara başvuran `session.json` atomik yazılır; eski içerikler en
//! son silinir. Bu sırayla herhangi bir anda çökme bir önceki tutarlı oturumu bırakır.
use crate::fsutil::{move_aside, write_atomic};
use crate::vault::Secret;
use rp_text::{Eol, FileFormat, FileStamp, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

/// Bundan büyük kirli belgeler yedeklenmez, çıkışta sorulur.
pub const MAX_BACKUP: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub docs: Vec<DocEntry>,
    pub panes: Vec<PaneEntry>,
    pub focused: usize,
    pub ratio: f32,
    pub folder: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocEntry {
    pub uid: u64,
    pub path: Option<String>,
    pub untitled: u32,
    /// Kaydedilmemiş içeriğin slot klasöründeki dosyası.
    pub backup: Option<String>,
    pub format: FormatEntry,
    pub saved_format: FormatEntry,
    pub stamp: Option<StampEntry>,
    /// Yalnızca elle seçilmişse.
    pub language: Option<String>,
    /// Yedek parolayla şifreli.
    pub sealed: bool,
    /// Dosya birebir geri yazılamıyor; kaydetmeden önce sorulmalı.
    pub lossy: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneEntry {
    pub tabs: Vec<TabEntry>,
    pub active: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabEntry {
    pub doc: u64,
    pub anchor: usize,
    pub head: usize,
    pub bookmarks: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormatEntry {
    pub encoding: String,
    pub bom: bool,
    pub eol: String,
}

impl From<FileFormat> for FormatEntry {
    fn from(f: FileFormat) -> Self {
        Self {
            encoding: f.encoding.name().to_owned(),
            bom: f.bom,
            eol: crate::documents::eol_name(f.eol).to_owned(),
        }
    }
}

impl FormatEntry {
    pub fn to_format(&self) -> FileFormat {
        FileFormat {
            encoding: encoding_rs::Encoding::for_label(self.encoding.as_bytes())
                .unwrap_or(encoding_rs::UTF_8),
            bom: self.bom,
            eol: match self.eol.as_str() {
                "LF" => Eol::Lf,
                "CR" => Eol::Cr,
                _ => Eol::CrLf,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StampEntry {
    pub len: u64,
    pub modified: Option<(u64, u32)>,
}

impl From<FileStamp> for StampEntry {
    fn from(s: FileStamp) -> Self {
        Self {
            len: s.len,
            modified: s
                .modified
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| (d.as_secs(), d.subsec_nanos())),
        }
    }
}

impl StampEntry {
    pub fn to_stamp(self) -> FileStamp {
        FileStamp {
            len: self.len,
            modified: self
                .modified
                .and_then(|(s, n)| UNIX_EPOCH.checked_add(Duration::new(s, n.min(999_999_999)))),
        }
    }
}

/// Kilitli bir slot. Kilit, değer düşünce kalkar.
struct Slot {
    dir: PathBuf,
    _lock: File,
}

impl Slot {
    /// `None`: başka örnek kullanıyor.
    fn acquire(dir: PathBuf) -> io::Result<Option<Self>> {
        fs::create_dir_all(&dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { dir, _lock: lock })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }
    fn manifest_path(&self) -> PathBuf {
        self.dir.join("session.json")
    }
    fn backups(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".bak"))
            .collect();
        v.sort();
        v
    }
    /// Bildirim yok ya da bozuksa sahipsiz yedekler adsız belge olarak kurtarılır.
    fn read(&self) -> io::Result<Manifest> {
        let path = self.manifest_path();
        match fs::read(&path) {
            Ok(bytes) => {
                if let Ok(m) = serde_json::from_slice::<Manifest>(&bytes) {
                    return Ok(m);
                }
                move_aside(&path)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut m = Manifest::default();
        let mut files = self.backups();
        // Aynı belgenin birden çok yedeği varsa en yenisi kazanır.
        files.sort_by_key(|f| {
            std::cmp::Reverse(fs::metadata(self.dir.join(f)).and_then(|m| m.modified()).ok())
        });
        for (i, file) in files.into_iter().enumerate() {
            let hex = file.split('-').next().unwrap_or_default();
            let uid = u64::from_str_radix(hex, 16).unwrap_or(i as u64 + 1);
            if m.docs.iter().any(|d| d.uid == uid) {
                continue;
            }
            m.docs.push(DocEntry {
                uid,
                untitled: i as u32 + 1,
                sealed: self.is_sealed(&file),
                backup: Some(file),
                ..Default::default()
            });
        }
        Ok(m)
    }
    fn is_sealed(&self, file: &str) -> bool {
        let mut head = [0; 64];
        let read = File::open(self.dir.join(file)).and_then(|mut f| f.read(&mut head));
        read.is_ok_and(|n| crate::vault::is_sealed_backup(&head[..n]))
    }
    /// Slotta yalnızca `rest` kalır.
    fn clear(&self, rest: &Manifest) {
        // Önce bildirim: yarıda kalırsa yedekler sahipsiz kalıp yeniden kurtarılmasın diye
        // boş da olsa bir bildirim bırakılır.
        if write_manifest(&self.manifest_path(), rest).is_ok() {
            self.sweep(rest);
        }
    }
    /// Bildirimde geçmeyen yedekleri siler.
    fn sweep(&self, m: &Manifest) {
        let used: HashSet<&str> = m.docs.iter().filter_map(|d| d.backup.as_deref()).collect();
        for f in self.backups() {
            if !used.contains(f.as_str()) {
                let _ = fs::remove_file(self.dir.join(f));
            }
        }
    }
}

fn write_manifest(path: &Path, m: &Manifest) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(m).map_err(io::Error::other)?;
    write_atomic(path, |w| w.write_all(&json))
}

struct Adopted {
    slot: Slot,
    /// Yedeği okunamayan belgeler; slotta kalır, sonraki açılışta yeniden denenir.
    rest: Manifest,
}

pub struct Session {
    slot: Slot,
    /// İçeriği bize kopyalanmış, ilk başarılı yazmadan sonra boşaltılacak slotlar.
    adopted: Vec<Adopted>,
}

pub type Content = (String, Snapshot, Option<Arc<Secret>>);

/// Arka planda yazılacak iş.
pub struct BackupJob {
    /// Dosya adı, metin ve şifreli belgeyse parolası.
    pub contents: Vec<Content>,
    pub manifest: Manifest,
}

impl Session {
    /// Boş bir slot sahiplenir ve sahipsiz tüm oturumları birleştirir.
    pub fn open(root: &Path) -> io::Result<(Self, Manifest)> {
        let mut n = 0;
        let slot = loop {
            match Slot::acquire(root.join(format!("slot-{n}")))? {
                Some(s) => break s,
                None if n > 256 => return Err(io::ErrorKind::WouldBlock.into()),
                None => n += 1,
            }
        };
        let mut manifest = slot.read()?;
        let mut adopted = vec![];
        let others = fs::read_dir(root)?.flatten().map(|e| e.path());
        for dir in others.filter(|d| *d != slot.dir && d.join("lock").is_file()) {
            let Ok(Some(other)) = Slot::acquire(dir) else {
                continue;
            };
            if let Ok(m) = other.read()
                && !m.docs.is_empty()
            {
                let rest = merge(&mut manifest, m, &other, &slot);
                adopted.push(Adopted { slot: other, rest });
            }
        }
        Ok((Self { slot, adopted }, manifest))
    }
    /// Devralınamayan yedek dosyaları.
    pub fn unread(&self) -> Vec<PathBuf> {
        let docs = self
            .adopted
            .iter()
            .flat_map(|a| a.rest.docs.iter().map(|d| (&a.slot, d)));
        docs.filter_map(|(s, d)| Some(s.dir.join(d.backup.as_ref()?)))
            .collect()
    }
    pub fn dir(&self) -> &Path {
        &self.slot.dir
    }
    /// Arka plan iş parçacığından çağrılır; aynı anda tek yazma yapılmalıdır.
    pub fn write(&mut self, job: &BackupJob) -> io::Result<()> {
        for (name, snapshot, secret) in &job.contents {
            if let Some(s) = secret {
                let sealed = s.seal_backup(&snapshot.read(0..snapshot.len()))?;
                write_atomic(&self.slot.dir.join(name), |w| w.write_all(&sealed))?;
                continue;
            }
            write_atomic(&self.slot.dir.join(name), |w| {
                snapshot
                    .chunks(0..snapshot.len())
                    .try_for_each(|c| w.write_all(c))
            })?;
        }
        write_manifest(&self.slot.manifest_path(), &job.manifest)?;
        for a in self.adopted.drain(..) {
            a.slot.clear(&a.rest);
        }
        self.slot.sweep(&job.manifest);
        Ok(())
    }
}

/// `from` slotundaki oturumu `into` içine ekler. Yedekler önce kopyalanır, kaynak silinmez.
/// Yedeği okunamayan belgeler atlanır ve döndürülür; diğerlerini engellemez.
fn merge(into: &mut Manifest, from: Manifest, src: &Slot, dst: &Slot) -> Manifest {
    let known: HashSet<u64> = into.docs.iter().map(|d| d.uid).collect();
    let open: HashSet<String> = into
        .docs
        .iter()
        .filter_map(|d| d.path.as_deref())
        .map(|p| crate::documents::path_key(Path::new(p)))
        .collect();
    // Aynı uid: önceki devralma yarıda kesilmiş. Temiz ve zaten açık dosya: yinelenmesin.
    let candidates = from
        .docs
        .into_iter()
        .filter(|d| !known.contains(&d.uid))
        .filter(|d| {
            d.backup.is_some()
                || d.path
                    .as_deref()
                    .is_some_and(|p| !open.contains(&crate::documents::path_key(Path::new(p))))
        });
    let (mut fresh, mut unread) = (vec![], vec![]);
    for mut d in candidates {
        if let Some(b) = &d.backup {
            match fs::read(src.dir.join(b)) {
                Ok(bytes) => {
                    if write_atomic(&dst.dir.join(b), |w| w.write_all(&bytes)).is_err() {
                        unread.push(d);
                        continue;
                    }
                }
                // Yedek yoksa yeniden denenecek bir şey de yoktur; dosyanın kendisi açılır.
                Err(e) if e.kind() == io::ErrorKind::NotFound => d.backup = None,
                Err(_) => {
                    unread.push(d);
                    continue;
                }
            }
        }
        if d.backup.is_some() || d.path.is_some() {
            fresh.push(d);
        }
    }
    let ids: HashSet<u64> = fresh.iter().map(|d| d.uid).collect();
    if into.panes.is_empty() {
        into.panes.push(PaneEntry::default());
    }
    for t in from.panes.iter().flat_map(|p| &p.tabs) {
        let tabs = &mut into.panes[0].tabs;
        if ids.contains(&t.doc) && !tabs.iter().any(|x| x.doc == t.doc) {
            tabs.push(t.clone());
        }
    }
    into.docs.extend(fresh);
    Manifest {
        docs: unread,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    fn doc(uid: u64, content: &str) -> (DocEntry, Content) {
        let file = format!("{uid:016x}-0-1.bak");
        let entry = DocEntry {
            uid,
            untitled: uid as u32,
            backup: Some(file.clone()),
            ..Default::default()
        };
        (entry, (file, Buffer::from_bytes(content.into()).snapshot(), None))
    }
    fn job(docs: &[(u64, &str)]) -> BackupJob {
        let (docs, contents): (Vec<_>, Vec<_>) = docs.iter().map(|(u, c)| doc(*u, c)).unzip();
        let tabs = docs
            .iter()
            .map(|d| TabEntry {
                doc: d.uid,
                ..Default::default()
            })
            .collect();
        BackupJob {
            contents,
            manifest: Manifest {
                docs,
                panes: vec![PaneEntry { tabs, active: 0 }],
                ..Default::default()
            },
        }
    }
    fn contents(s: &Session, m: &Manifest) -> Vec<String> {
        let mut v: Vec<_> = m
            .docs
            .iter()
            .map(|d| fs::read_to_string(s.dir().join(d.backup.as_ref().unwrap())).unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn crash_and_restore() {
        let root = tempfile::tempdir().unwrap();
        let (mut s, m) = Session::open(root.path()).unwrap();
        assert!(m.docs.is_empty());
        s.write(&job(&[(1, "bir"), (2, "iki")])).unwrap();
        // Belge 2 kapandı: yedeği silinir.
        s.write(&BackupJob {
            contents: vec![],
            manifest: job(&[(1, "")]).manifest,
        })
        .unwrap();
        drop(s);
        let (s, m) = Session::open(root.path()).unwrap();
        assert_eq!(contents(&s, &m), ["bir"]);
        assert_eq!(s.slot.backups().len(), 1);
    }

    #[test]
    fn two_instances_do_not_touch_each_other() {
        let root = tempfile::tempdir().unwrap();
        let (mut a, _) = Session::open(root.path()).unwrap();
        a.write(&job(&[(1, "a")])).unwrap();
        let (mut b, m) = Session::open(root.path()).unwrap();
        assert!(m.docs.is_empty());
        assert_ne!(a.dir(), b.dir());
        b.write(&job(&[(2, "b")])).unwrap();
        a.write(&job(&[(1, "a2")])).unwrap();
        drop((a, b));
        // Sonraki açılış ikisini de toplar, kaynak slot ancak yazdıktan sonra boşalır.
        let (mut c, m) = Session::open(root.path()).unwrap();
        assert_eq!(contents(&c, &m), ["a2", "b"]);
        assert_eq!(c.adopted[0].slot.backups().len(), 1);
        drop(c);
        (c, _) = Session::open(root.path()).unwrap();
        c.write(&BackupJob {
            contents: vec![],
            manifest: m.clone(),
        })
        .unwrap();
        drop(c);
        let (c, m2) = Session::open(root.path()).unwrap();
        assert_eq!(m2.docs.len(), 2);
        assert_eq!(contents(&c, &m2), ["a2", "b"]);
    }

    #[test]
    fn interrupted_adoption_does_not_duplicate() {
        let root = tempfile::tempdir().unwrap();
        let (mut a, _) = Session::open(root.path()).unwrap();
        let (mut b, _) = Session::open(root.path()).unwrap();
        // Bildirim birleşik yazıldı ama kaynak slot temizlenemeden çöktü.
        a.write(&job(&[(1, "a"), (2, "b")])).unwrap();
        b.write(&job(&[(2, "b")])).unwrap();
        drop((a, b));
        let (s, m) = Session::open(root.path()).unwrap();
        assert_eq!(contents(&s, &m), ["a", "b"]);
    }

    #[test]
    fn corrupt_manifest_recovers_backups() {
        let root = tempfile::tempdir().unwrap();
        let (mut s, _) = Session::open(root.path()).unwrap();
        s.write(&job(&[(7, "önemli")])).unwrap();
        fs::write(s.slot.manifest_path(), b"{bozuk").unwrap();
        drop(s);
        let (s, m) = Session::open(root.path()).unwrap();
        assert_eq!(m.docs[0].uid, 7);
        assert_eq!(contents(&s, &m), ["önemli"]);
    }

    #[test]
    fn format_and_stamp_round_trip() {
        let f = FileFormat {
            encoding: encoding_rs::WINDOWS_1254,
            bom: true,
            eol: Eol::Cr,
        };
        assert_eq!(FormatEntry::from(f).to_format(), f);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a");
        fs::write(&p, "x").unwrap();
        let s = FileStamp::of(&p).unwrap();
        assert_eq!(StampEntry::from(s).to_stamp(), s);
    }
}
