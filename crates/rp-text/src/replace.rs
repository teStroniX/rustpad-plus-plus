//! Dosyanın atomik yer değiştirmesi ve özniteliklerin korunması.
//!
//! Ölçüm (Windows 10 19045, NTFS): `std::fs::rename` POSIX semantiğiyle çalışır ve
//! hedefin eşlenmiş bölümü olsa da atomik olarak yerine geçer; eski içerik eşleme kapanana
//! dek okunur. Bunu desteklemeyen dosya sistemlerinde asıl dosya kenara alınır ve
//! eşleme kapanınca silinir.

use crate::file::FileError;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Eşlemesi açık olduğu için henüz silinemeyen eski dosyalar.
static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Eşlemeyle birlikte tutulur; eşleme kapandıktan sonra bekleyenleri siler.
pub(crate) struct SweepOnDrop;

impl Drop for SweepOnDrop {
    fn drop(&mut self) {
        sweep();
    }
}

fn sweep() {
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    pending.retain(|p| matches!(fs::remove_file(p), Err(e) if e.kind() != io::ErrorKind::NotFound));
}

/// Hedefin klasöründe geçici dosya. Hedef varsa erişim izinleri yazmadan önce kopyalanır.
pub(crate) fn temp_for(target: &Path) -> io::Result<tempfile::NamedTempFile<File>> {
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let encrypted = platform::encrypted(target);
    let tmp = tempfile::Builder::new().prefix(".rp-tmp-").make_in(dir, |p| {
        let mut o = OpenOptions::new();
        o.read(true).write(true).create_new(true);
        platform::set_encrypted(&mut o, encrypted);
        o.open(p)
    })?;
    if target.exists() {
        platform::copy_security(target, tmp.path())?;
    }
    Ok(tmp)
}

/// Diske işlenmiş geçici dosyayı hedefin yerine geçirir. `check` her denemeden hemen önce
/// çalışır; hata verirse hedefe dokunulmaz.
pub(crate) fn commit(
    tmp: tempfile::NamedTempFile<File>,
    target: &Path,
    check: impl Fn() -> Result<(), FileError>,
) -> Result<(), FileError> {
    if target.exists() {
        platform::copy_attributes(target, tmp.as_file(), tmp.path())?;
    }
    // Dosya tutamacı kapanır; hata halinde `tmp` düşerken geçici dosyayı siler.
    let tmp = tmp.into_temp_path();
    let mut wait = 10;
    loop {
        check()?;
        let Err(e) = fs::rename(&tmp, target) else {
            return Ok(());
        };
        if !platform::is_busy(&e) {
            return Err(e.into());
        }
        // Virüs tarayıcı gibi kısa süreli kilitler için birkaç deneme.
        if wait > 160 {
            return swap_aside(&tmp, target).map_err(|_| e.into());
        }
        std::thread::sleep(Duration::from_millis(wait));
        wait *= 2;
    }
}

/// Yedek yol: aslı kenara al, yenisini yerine koy; olmazsa aslını geri getir.
fn swap_aside(tmp: &Path, target: &Path) -> io::Result<()> {
    let mut aside = tmp.as_os_str().to_owned();
    aside.push(".old");
    let aside = PathBuf::from(aside);
    fs::rename(target, &aside)?;
    if let Err(e) = fs::rename(tmp, target) {
        fs::rename(&aside, target)?;
        return Err(e);
    }
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    pending.push(aside);
    drop(pending);
    sweep();
    Ok(())
}

#[cfg(windows)]
mod platform {
    use std::fs::{File, FileTimes, OpenOptions};
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::{FileTimesExt, MetadataExt, OpenOptionsExt};
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_USER_MAPPED_FILE,
    };
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, GetFileSecurityW, SetFileSecurityW};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_HIDDEN,
        FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
    };

    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let abs = std::path::absolute(path)?;
        let mut w: Vec<u16> = abs.as_os_str().encode_wide().collect();
        // Uzun yollar `\\?\` öneki ister.
        let slashes = [u16::from(b'\\'); 2];
        if w.len() >= 248 && !w.starts_with(&r"\\?\".encode_utf16().collect::<Vec<_>>()) {
            let prefix = if w.starts_with(&slashes) {
                w.drain(..2);
                r"\\?\UNC\"
            } else {
                r"\\?\"
            };
            w.splice(..0, prefix.encode_utf16());
        }
        w.push(0);
        Ok(w)
    }

    pub fn is_busy(e: &io::Error) -> bool {
        e.raw_os_error().is_some_and(|c| {
            [
                ERROR_ACCESS_DENIED,
                ERROR_SHARING_VIOLATION,
                ERROR_USER_MAPPED_FILE,
            ]
            .contains(&(c as u32))
        })
    }
    pub fn encrypted(target: &Path) -> bool {
        std::fs::metadata(target).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED != 0)
    }
    pub fn set_encrypted(o: &mut OpenOptions, on: bool) {
        if on {
            o.attributes(FILE_ATTRIBUTE_ENCRYPTED);
        }
    }

    /// Dosyanın erişim listesi (DACL); desteklenmiyorsa `None`.
    fn dacl(path: &[u16]) -> Option<Vec<u64>> {
        let mut need = 0;
        // GÜVENLİK: ilk çağrı yalnızca boyutu sorar.
        unsafe {
            GetFileSecurityW(
                path.as_ptr(),
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                0,
                &mut need,
            );
        }
        // `u64`: tanımlayıcı hizalı bellek ister.
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        // GÜVENLİK: tampon en az `need` bayttır.
        let ok = need > 0
            && unsafe {
                GetFileSecurityW(
                    path.as_ptr(),
                    DACL_SECURITY_INFORMATION,
                    buf.as_mut_ptr().cast(),
                    need,
                    &mut need,
                )
            } != 0;
        ok.then_some(buf)
    }

    pub fn copy_security(from: &Path, to: &Path) -> io::Result<()> {
        let (from, to) = (wide(from)?, wide(to)?);
        let Some(mut want) = dacl(&from) else {
            return Ok(());
        };
        if dacl(&to).as_ref() == Some(&want) {
            return Ok(());
        }
        // SE_DACL_AUTO_INHERITED, ancak SE_DACL_AUTO_INHERIT_REQ ile birlikte korunur
        // (denetim alanı tanımlayıcının 2. baytında).
        if want[0] >> 16 & 0x400 != 0 {
            want[0] |= 0x100 << 16;
        }
        // GÜVENLİK: `want` geçerli bir güvenlik tanımlayıcısıdır.
        let ok =
            unsafe { SetFileSecurityW(to.as_ptr(), DACL_SECURITY_INFORMATION, want.as_mut_ptr().cast()) };
        // Kısıtlı dosyanın içeriği daha geniş izinle yazılmasın diye hata verilir.
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn copy_attributes(from: &Path, to: &File, to_path: &Path) -> io::Result<()> {
        let m = std::fs::metadata(from)?;
        if let Ok(t) = m.created() {
            // Oluşturma zamanı yalnızca bilgi amaçlıdır.
            let _ = to.set_times(FileTimes::new().set_created(t));
        }
        let keep = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
        let attrs = m.file_attributes() & keep | FILE_ATTRIBUTE_ARCHIVE;
        let path = wide(to_path)?;
        // GÜVENLİK: `path` NUL ile biter.
        if unsafe { SetFileAttributesW(path.as_ptr(), attrs) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::path::Path;

    pub fn is_busy(_: &io::Error) -> bool {
        false
    }
    pub fn encrypted(_: &Path) -> bool {
        false
    }
    pub fn set_encrypted(_: &mut OpenOptions, _: bool) {}
    pub fn copy_security(from: &Path, to: &Path) -> io::Result<()> {
        std::fs::set_permissions(to, std::fs::metadata(from)?.permissions())
    }
    pub fn copy_attributes(_: &Path, _: &File, _: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_aside_keeps_mapping_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let (new, target) = (dir.path().join("new"), dir.path().join("target"));
        fs::write(&new, "yeni").unwrap();
        fs::write(&target, "eski").unwrap();
        // GÜVENLİK: dosyayı yalnızca bu test kullanır.
        let map = unsafe { memmap2::Mmap::map(&File::open(&target).unwrap()).unwrap() };
        swap_aside(&new, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), "yeni".as_bytes());
        assert_eq!(&map[..], b"eski");
        drop(map);
        drop(SweepOnDrop);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn swap_aside_restores_original() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "eski").unwrap();
        assert!(swap_aside(&dir.path().join("yok"), &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"eski");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
