//! Dosya açma/kaydetme ve sistem pencereleri. Hepsi arka planda çalışır.
use crate::documents::{DocId, Document};
use crate::jobs::{DialogResult, Fault, Jobs, Msg};
use crate::vault::{self, Secret};
use age::secrecy::{ExposeSecret, SecretString};
use rp_text::{Encoding, FileError, FileFormat, FileStamp, LoadedFile, Snapshot};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Bir yolu açmanın sonucu. Yolun ne olduğuna da arka planda bakılır; ölü ağ yolu arayüzü kilitlemesin.
pub enum Opened {
    File(Box<LoadedFile>, Option<PathBuf>, Option<Arc<Secret>>),
    Folder,
    Missing,
}

/// `known`: dosya şifreliyse denenecek parolalar.
/// `previous`: dosya bu damgadan beri değişmediyse kullanılacak kodlama.
pub fn load(
    jobs: &Jobs,
    doc: &Document,
    path: PathBuf,
    encoding: Option<Encoding>,
    previous: Option<(Encoding, FileStamp)>,
    known: Vec<SecretString>,
) {
    let (id, generation) = (doc.id, doc.generation);
    let secret = doc.secret.clone();
    let msg = move |result| Msg::Loaded {
        doc: id,
        generation,
        result,
    };
    jobs.spawn(
        move |_| {
            let same = |(e, s)| FileStamp::of(&path).is_ok_and(|now| now == s).then_some(e);
            let encoding = encoding.or_else(|| previous.and_then(same));
            if vault::is_sealed_file(&path).unwrap_or(false) {
                let opened = open_sealed(&path, encoding, secret, &known);
                return msg(
                    opened.map(|(f, s)| Opened::File(f.into(), std::fs::canonicalize(&path).ok(), Some(s)))
                );
            }
            msg(match rp_text::open(&path, encoding) {
                Ok(f) => Ok(Opened::File(f.into(), std::fs::canonicalize(&path).ok(), None)),
                Err(e) => match std::fs::metadata(&path) {
                    Ok(m) if m.is_dir() => Ok(Opened::Folder),
                    Err(m) if m.kind() == ErrorKind::NotFound => Ok(Opened::Missing),
                    _ => Err(Fault::File(e)),
                },
            })
        },
        move || msg(Err(Fault::Panic)),
    );
}

/// Çözülen içerik yalnızca bellekte durur.
fn open_sealed(
    path: &Path,
    encoding: Option<Encoding>,
    secret: Option<Arc<Secret>>,
    known: &[SecretString],
) -> Result<(LoadedFile, Arc<Secret>), Fault> {
    let (sealed, stamp) = vault::read_limited(path)?;
    let (plain, passphrase) = vault::unseal(&sealed, known)?;
    let same = |s: &Arc<Secret>| s.passphrase.expose_secret() == passphrase.expose_secret();
    let secret = match secret.filter(same) {
        Some(s) => s,
        None => Secret::new(passphrase)?,
    };
    Ok((rp_text::open_bytes(plain, stamp, encoding)?, secret))
}

pub fn restore(jobs: &Jobs, doc: DocId, path: PathBuf, sealed: bool, known: Vec<SecretString>) {
    let read = move || {
        let bytes = std::fs::read(path)?;
        if sealed {
            let (plain, secret) = vault::unseal_backup(&bytes, &known)?;
            Ok((plain, Some(secret)))
        } else {
            Ok((bytes, None))
        }
    };
    jobs.spawn(
        move |_| Msg::Restored { doc, result: read() },
        move || Msg::Restored {
            doc,
            result: Err(Fault::Panic),
        },
    );
}

/// Kaydetmeden önce diskte beklenen durum.
#[derive(Clone, Copy, Debug)]
pub enum Expect {
    /// Kullanıcı üzerine yazmayı onayladı.
    Anything,
    Missing,
    Stamp(FileStamp),
}

#[derive(Debug)]
pub enum SaveOutcome {
    Saved(FileStamp),
    /// Dosya diskte beklenmedik biçimde değişmiş; dokunulmadı.
    Conflict,
    Unencodable(&'static str),
    Failed(Fault),
}

/// `secret` varsa dosya onunla şifrelenir.
pub fn save_blocking(
    s: &Snapshot,
    path: &Path,
    format: &FileFormat,
    expect: Expect,
    secret: Option<&Secret>,
) -> SaveOutcome {
    match (expect, FileStamp::of(path)) {
        (Expect::Missing, Ok(_)) => return SaveOutcome::Conflict,
        // Durumu bilinemiyorsa üzerine yazma.
        (Expect::Missing, Err(e)) if e.kind() != ErrorKind::NotFound => {
            return SaveOutcome::Failed(e.into());
        }
        _ => {}
    }
    // Damga, yazma sürerken yapılan değişiklik de görülsün diye yer değiştirmeden hemen önce
    // yeniden denetlenir. Silinmiş dosya yeniden oluşturulur.
    let expected = match expect {
        Expect::Stamp(s) => Some(s),
        Expect::Anything | Expect::Missing => None,
    };
    let written = match secret {
        None => rp_text::save_checked(s, path, format, expected),
        Some(_) if s.len() as u64 > vault::MAX_SEALED => return SaveOutcome::Failed(Fault::TooLarge),
        Some(secret) => rp_text::to_bytes(s, format).and_then(|plain| {
            let sealed = vault::seal(&secret.passphrase, &plain).map_err(|e| match e {
                Fault::File(e) => e,
                e => std::io::Error::other(format!("{e:?}")).into(),
            })?;
            rp_text::save_bytes(&sealed, path, expected)
        }),
    };
    match written {
        Ok(stamp) => SaveOutcome::Saved(stamp),
        Err(FileError::Changed) => SaveOutcome::Conflict,
        Err(FileError::Unencodable { encoding, .. }) => SaveOutcome::Unencodable(encoding),
        Err(e) => SaveOutcome::Failed(Fault::File(e)),
    }
}

/// Kaydı başlatır; süren kayıt varsa bitince yinelenecek şekilde işaretler.
pub fn save(jobs: &Jobs, doc: &mut Document, path: PathBuf, expect: Expect) {
    let format = doc.format;
    let id = doc.id;
    let secret = doc.secret.clone();
    let Some(snapshot) = doc.begin_save(path.clone()) else {
        return;
    };
    jobs.spawn(
        move |_| Msg::Saved {
            doc: id,
            outcome: save_blocking(&snapshot, &path, &format, expect, secret.as_deref()),
        },
        move || Msg::Saved {
            doc: id,
            outcome: SaveOutcome::Failed(Fault::Panic),
        },
    );
}

pub enum DialogRequest {
    Open {
        dir: Option<PathBuf>,
    },
    Folder {
        dir: Option<PathBuf>,
    },
    SearchFolder {
        dir: Option<PathBuf>,
    },
    SaveAs {
        doc: DocId,
        dir: Option<PathBuf>,
        name: String,
    },
    Compare {
        doc: DocId,
        dir: Option<PathBuf>,
    },
    /// Kolay erişimdeki klasöre eklenecek dosyalar.
    Quick {
        dir: Option<PathBuf>,
        folder: Option<u64>,
    },
}

/// Sistem pencereleri; testler sahtesini verir.
pub trait Dialogs {
    fn show(&mut self, req: DialogRequest, jobs: &Jobs, frame: &eframe::Frame);
}

pub struct NativeDialogs;

impl Dialogs for NativeDialogs {
    fn show(&mut self, req: DialogRequest, jobs: &Jobs, frame: &eframe::Frame) {
        let mut d = rfd::FileDialog::new().set_parent(frame);
        let (DialogRequest::Open { dir }
        | DialogRequest::Folder { dir }
        | DialogRequest::SearchFolder { dir }
        | DialogRequest::Compare { dir, .. }
        | DialogRequest::Quick { dir, .. }
        | DialogRequest::SaveAs { dir, .. }) = &req;
        if let Some(dir) = dir {
            d = d.set_directory(dir);
        }
        let cancelled = match &req {
            DialogRequest::Open { .. } => DialogResult::Open(vec![]),
            DialogRequest::Folder { .. } => DialogResult::Folder(None),
            DialogRequest::SearchFolder { .. } => DialogResult::SearchFolder(None),
            DialogRequest::SaveAs { doc, .. } => DialogResult::SaveAs(*doc, None),
            DialogRequest::Compare { doc, .. } => DialogResult::Compare(*doc, None),
            DialogRequest::Quick { folder, .. } => DialogResult::Quick(vec![], *folder),
        };
        jobs.spawn(
            move |_| {
                Msg::Dialog(match req {
                    DialogRequest::Open { .. } => DialogResult::Open(d.pick_files().unwrap_or_default()),
                    DialogRequest::Folder { .. } => DialogResult::Folder(d.pick_folder()),
                    DialogRequest::SearchFolder { .. } => DialogResult::SearchFolder(d.pick_folder()),
                    DialogRequest::Compare { doc, .. } => DialogResult::Compare(doc, d.pick_file()),
                    DialogRequest::Quick { folder, .. } => {
                        DialogResult::Quick(d.pick_files().unwrap_or_default(), folder)
                    }
                    DialogRequest::SaveAs { doc, name, .. } => {
                        DialogResult::SaveAs(doc, d.set_file_name(name).save_file())
                    }
                })
            },
            move || Msg::Dialog(cancelled),
        );
    }
}

type Watched = Vec<(DocId, PathBuf, FileStamp)>;

#[derive(Default)]
struct WatchState {
    files: Watched,
    focused: bool,
    poke: bool,
    stop: bool,
}

/// Açık dosyaların diskteki halini izler. Değişiklik yoksa arayüzü hiç uyandırmaz.
pub struct Watcher(Arc<(Mutex<WatchState>, Condvar)>);

impl Watcher {
    pub fn start(jobs: Jobs, interval: Duration) -> Self {
        let shared = Arc::new((Mutex::new(WatchState::default()), Condvar::new()));
        let s = shared.clone();
        std::thread::spawn(move || {
            let (m, cv) = &*s;
            // Aynı değişiklik tekrar tekrar bildirilmesin.
            let mut told: Vec<(DocId, FileStamp, Option<FileStamp>)> = vec![];
            loop {
                let files = {
                    let Ok(g) = m.lock() else { return };
                    let Ok((mut g, _)) = cv.wait_timeout_while(g, interval, |g| !g.poke && !g.stop) else {
                        return;
                    };
                    if g.stop {
                        return;
                    }
                    let run = std::mem::take(&mut g.poke) || g.focused;
                    if run { g.files.clone() } else { continue }
                };
                let changed = changes(&files);
                told.retain(|t| changed.contains(t));
                let fresh: Vec<_> = changed.into_iter().filter(|c| !told.contains(c)).collect();
                if !fresh.is_empty() {
                    told.extend(&fresh);
                    jobs.send(Msg::Disk(fresh));
                }
            }
        });
        Self(shared)
    }
    /// `poke`: hemen denetle (pencere odağı aldı).
    pub fn update(&self, files: Watched, focused: bool, poke: bool) {
        if let Ok(mut g) = self.0.0.lock() {
            g.files = files;
            g.focused = focused;
            g.poke |= poke;
        }
        if poke {
            self.0.1.notify_all();
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.0.lock() {
            g.stop = true;
        }
        self.0.1.notify_all();
    }
}

fn changes(files: &Watched) -> Vec<(DocId, FileStamp, Option<FileStamp>)> {
    files
        .iter()
        .filter_map(|(id, path, old)| match FileStamp::of(path) {
            Ok(now) if now != *old => Some((*id, *old, Some(now))),
            Err(e) if e.kind() == ErrorKind::NotFound => Some((*id, *old, None)),
            // Geçici ağ hatası silinme sayılmaz.
            _ => None,
        })
        .collect()
}

/// Gezgin'de dosyayı seçili gösterir.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    let mut c;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c = std::process::Command::new("explorer.exe");
        // explorer kendi tırnak kuralını kullanır; standart kaçış yolu bozar.
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(path);
        arg.push("\"");
        c.raw_arg(arg);
    }
    #[cfg(not(windows))]
    {
        c = std::process::Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
    }
    c.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rp_text::Buffer;

    fn snap(s: &str) -> Snapshot {
        Buffer::from_bytes(s.into()).snapshot()
    }

    #[test]
    fn save_refuses_unexpected_disk_state() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        let f = FileFormat::default();
        let SaveOutcome::Saved(stamp) = save_blocking(&snap("bir"), &p, &f, Expect::Missing, None) else {
            panic!()
        };
        assert!(matches!(
            save_blocking(&snap("x"), &p, &f, Expect::Missing, None),
            SaveOutcome::Conflict
        ));
        std::fs::write(&p, "dışarıdan").unwrap();
        assert!(matches!(
            save_blocking(&snap("x"), &p, &f, Expect::Stamp(stamp), None),
            SaveOutcome::Conflict
        ));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "dışarıdan");
        assert!(matches!(
            save_blocking(&snap("x"), &p, &f, Expect::Anything, None),
            SaveOutcome::Saved(_)
        ));
        std::fs::remove_file(&p).unwrap();
        assert!(matches!(
            save_blocking(&snap("x"), &p, &f, Expect::Stamp(stamp), None),
            SaveOutcome::Saved(_)
        ));
    }

    #[test]
    fn save_into_missing_folder_fails() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("yok").join("a.txt");
        let r = save_blocking(&snap("x"), &p, &FileFormat::default(), Expect::Missing, None);
        assert!(matches!(r, SaveOutcome::Failed(_)));
    }

    #[test]
    fn detects_change_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        std::fs::write(&p, "a").unwrap();
        let old = FileStamp::of(&p).unwrap();
        let files = vec![(DocId(1), p.clone(), old)];
        assert!(changes(&files).is_empty());
        std::fs::write(&p, "ab").unwrap();
        assert_eq!(changes(&files)[0].2.unwrap().len, 2);
        std::fs::remove_file(&p).unwrap();
        assert_eq!(changes(&files)[0].2, None);
    }
}
